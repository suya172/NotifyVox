use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::core::models::{Priority, SpeechRequest};

pub const DEFAULT_MAX_CAPACITY: usize = 10; // SPEC F15

struct QueueInner {
    items: VecDeque<SpeechRequest>,
    active_priority: Option<Priority>,
    active_abort_token: Option<CancellationToken>,
    active_chunk_interrupt_token: Option<CancellationToken>,
}

/// 読み上げリクエストの FIFO キュー・高優先度割込み・上限破棄・中断制御を行う (SPEC §4.3 F13-F16, §6.1)
pub struct SpeechQueue {
    max_capacity: usize,
    inner: Mutex<QueueInner>,
    signal: Notify,
}

impl SpeechQueue {
    pub fn new(max_capacity: usize) -> Arc<Self> {
        assert!(max_capacity >= 1, "max_capacity must be >= 1");
        Arc::new(Self {
            max_capacity,
            inner: Mutex::new(QueueInner {
                items: VecDeque::new(),
                active_priority: None,
                active_abort_token: None,
                active_chunk_interrupt_token: None,
            }),
            signal: Notify::new(),
        })
    }

    pub fn count(&self) -> usize {
        self.inner.lock().expect("SpeechQueue lock poisoned").items.len()
    }

    /// リクエストをキューに投入する。
    /// - 上限超過時は最も古い通常優先度（無ければ最古アイテム）を破棄してログ記録 (SPEC F15)。
    /// - 高優先度は既存の通常優先度より前（高優先度グループの末尾）へ挿入し、現在通常優先度を発話中ならチャンク境界割込みを発火する (SPEC F14)。
    pub fn enqueue(&self, request: SpeechRequest) {
        let mut interrupt_to_trigger: Option<CancellationToken> = None;
        let app_name_for_log = request.source.app_name.clone();

        {
            let mut guard = self.inner.lock().expect("SpeechQueue lock poisoned");

            if guard.items.len() >= self.max_capacity {
                self.evict_oldest_unsafe(&mut guard);
            }

            if request.priority == Priority::High {
                // 既存の High の直後（最初の Normal の直前）に挿入
                let insert_pos = guard
                    .items
                    .iter()
                    .position(|item| item.priority != Priority::High)
                    .unwrap_or(guard.items.len());
                guard.items.insert(insert_pos, request);

                // 現在発話中のアイテムが Normal ならチャンク境界で割り込む (SPEC F14)
                if guard.active_priority == Some(Priority::Normal) {
                    if let Some(tok) = &guard.active_chunk_interrupt_token {
                        if !tok.is_cancelled() {
                            interrupt_to_trigger = Some(tok.clone());
                        }
                    }
                }
            } else {
                guard.items.push_back(request);
            }
        }

        self.signal.notify_one();

        if let Some(tok) = interrupt_to_trigger {
            info!(app_name = %app_name_for_log, "高優先度通知の着信により現在の発話へチャンク境界割込みを要求します");
            tok.cancel();
        }
    }

    /// 次の読み上げリクエストを取り出す（アイテムが来るまで非同期待機）。
    pub async fn dequeue(&self, stop_token: &CancellationToken) -> Option<SpeechRequest> {
        loop {
            let notified = self.signal.notified();
            {
                let mut guard = self.inner.lock().expect("SpeechQueue lock poisoned");
                if let Some(item) = guard.items.pop_front() {
                    return Some(item);
                }
            }

            tokio::select! {
                _ = stop_token.cancelled() => return None,
                _ = notified => {}
            }
        }
    }

    /// 発話開始時に呼び出し、即時中断トークンおよびチャンク境界割込みトークンを発行する。
    pub fn begin_active_speech(
        self: &Arc<Self>,
        priority: Priority,
        parent_token: &CancellationToken,
    ) -> ActiveSpeechScope {
        let mut guard = self.inner.lock().expect("SpeechQueue lock poisoned");

        let abort_token = parent_token.child_token();
        let chunk_interrupt_token = abort_token.child_token();

        // 既にキュー先頭に High が待機しており、今回が Normal なら即割込み状態にする
        if priority == Priority::Normal
            && guard.items.front().is_some_and(|i| i.priority == Priority::High)
        {
            chunk_interrupt_token.cancel();
        }

        guard.active_priority = Some(priority);
        guard.active_abort_token = Some(abort_token.clone());
        guard.active_chunk_interrupt_token = Some(chunk_interrupt_token.clone());

        ActiveSpeechScope {
            queue: Arc::clone(self),
            abort_token,
            chunk_interrupt_token,
        }
    }

    /// SPEC F16: 現在の読み上げのみを即時停止する（後続のキューは維持）。
    pub fn stop_current(&self) {
        let abort_tok = {
            let guard = self.inner.lock().expect("SpeechQueue lock poisoned");
            guard.active_abort_token.clone()
        };
        if let Some(tok) = abort_tok {
            tok.cancel();
        }
    }

    /// SPEC F16: キューを全消去し、現在の読み上げも即時停止する。
    pub fn clear_all(&self) -> usize {
        let (removed, abort_tok) = {
            let mut guard = self.inner.lock().expect("SpeechQueue lock poisoned");
            let count = guard.items.len();
            guard.items.clear();
            (count, guard.active_abort_token.clone())
        };
        if let Some(tok) = abort_tok {
            tok.cancel();
        }
        removed
    }

    fn end_active_speech(&self) {
        let mut guard = self.inner.lock().expect("SpeechQueue lock poisoned");
        guard.active_priority = None;
        guard.active_chunk_interrupt_token = None;
        guard.active_abort_token = None;
    }

    fn evict_oldest_unsafe(&self, guard: &mut QueueInner) {
        let idx = guard
            .items
            .iter()
            .position(|item| item.priority == Priority::Normal)
            .unwrap_or(0);

        if let Some(dropped) = guard.items.remove(idx) {
            // SPEC §5: ログに本文は記録せずアプリ名とタイトルのみ記録
            warn!(
                max_capacity = self.max_capacity,
                app = %dropped.source.app_name,
                priority = ?dropped.priority,
                title = %dropped.source.title.as_deref().unwrap_or("(なし)"),
                "読み上げキュー上限超過のため古い通知を破棄しました"
            );
        }
    }
}

pub struct ActiveSpeechScope {
    queue: Arc<SpeechQueue>,
    pub abort_token: CancellationToken,
    pub chunk_interrupt_token: CancellationToken,
}

impl Drop for ActiveSpeechScope {
    fn drop(&mut self) {
        self.queue.end_active_speech();
    }
}

#[cfg(test)]
mod tests {
    use chrono::Local;

    use super::*;
    use crate::core::models::NotificationEvent;

    fn make_request(text: &str, priority: Priority) -> SpeechRequest {
        SpeechRequest {
            source: NotificationEvent {
                app_id: "App".to_string(),
                app_name: "App".to_string(),
                title: Some(text.to_string()),
                body: text.to_string(),
                received_at: Local::now().into(),
            },
            text: text.to_string(),
            speaker_id: 3,
            priority,
            is_test: false,
        }
    }

    #[tokio::test]
    async fn enqueue_high_priority_jumps_ahead_of_normal_and_signals_chunk_interrupt() {
        let queue = SpeechQueue::new(10);
        let root_ct = CancellationToken::new();

        let active_scope = queue.begin_active_speech(Priority::Normal, &root_ct);
        assert!(!active_scope.chunk_interrupt_token.is_cancelled());

        queue.enqueue(make_request("Normal-1", Priority::Normal));
        queue.enqueue(make_request("Normal-2", Priority::Normal));
        queue.enqueue(make_request("High-1", Priority::High));
        queue.enqueue(make_request("High-2", Priority::High));

        assert!(active_scope.chunk_interrupt_token.is_cancelled());
        assert!(!active_scope.abort_token.is_cancelled());

        let r1 = queue.dequeue(&root_ct).await.unwrap();
        let r2 = queue.dequeue(&root_ct).await.unwrap();
        let r3 = queue.dequeue(&root_ct).await.unwrap();
        let r4 = queue.dequeue(&root_ct).await.unwrap();

        assert_eq!(
            vec!["High-1", "High-2", "Normal-1", "Normal-2"],
            vec![r1.text, r2.text, r3.text, r4.text]
        );
    }

    #[tokio::test]
    async fn enqueue_exceeding_capacity_drops_oldest_normal_item() {
        let queue = SpeechQueue::new(3);
        let root_ct = CancellationToken::new();

        queue.enqueue(make_request("High-Keep", Priority::High));
        queue.enqueue(make_request("Normal-Oldest", Priority::Normal));
        queue.enqueue(make_request("Normal-Newer", Priority::Normal));

        queue.enqueue(make_request("Normal-Latest", Priority::Normal));
        assert_eq!(3, queue.count());

        let r1 = queue.dequeue(&root_ct).await.unwrap();
        let r2 = queue.dequeue(&root_ct).await.unwrap();
        let r3 = queue.dequeue(&root_ct).await.unwrap();

        assert_eq!(
            vec!["High-Keep", "Normal-Newer", "Normal-Latest"],
            vec![r1.text, r2.text, r3.text]
        );
    }

    #[test]
    fn clear_all_empties_queue_and_cancels_active_abort_token() {
        let queue = SpeechQueue::new(DEFAULT_MAX_CAPACITY);
        let root_ct = CancellationToken::new();
        let scope = queue.begin_active_speech(Priority::Normal, &root_ct);

        queue.enqueue(make_request("Item-1", Priority::Normal));
        queue.enqueue(make_request("Item-2", Priority::Normal));

        let removed = queue.clear_all();
        assert_eq!(2, removed);
        assert_eq!(0, queue.count());
        assert!(scope.abort_token.is_cancelled());
    }
}
