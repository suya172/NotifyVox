use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use chrono::{DateTime, Duration, Utc};
use tokio::sync::{broadcast, Mutex};
use tracing::warn;

use crate::core::models::HistoryEntry;
use crate::core::settings::NotifyVoxPaths;

const MAX_IN_MEMORY_ENTRIES: usize = 500;

/// JSON Lines 形式 (%LOCALAPPDATA%\NotifyVox\history.jsonl) による読み上げ履歴ストア (SPEC §4.7 F27-F28, §6.4, §13.5)
pub struct HistoryStore {
    file_path: PathBuf,
    io_gate: Mutex<()>,
    recent_cache: RwLock<VecDeque<HistoryEntry>>,
    tx: broadcast::Sender<HistoryEntry>,
}

impl HistoryStore {
    pub fn new(file_path: Option<PathBuf>) -> Self {
        let path = file_path.unwrap_or_else(NotifyVoxPaths::default_history_file_path);
        let initial = Self::load_initial_cache(&path);
        let (tx, _) = broadcast::channel(128);
        Self {
            file_path: path,
            io_gate: Mutex::new(()),
            recent_cache: RwLock::new(initial),
            tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HistoryEntry> {
        self.tx.subscribe()
    }

    pub async fn append(&self, entry: HistoryEntry) {
        {
            let mut cache = self.recent_cache.write().expect("History cache lock poisoned");
            cache.push_front(entry.clone());
            while cache.len() > MAX_IN_MEMORY_ENTRIES {
                cache.pop_back();
            }
        }

        {
            let _guard = self.io_gate.lock().await;
            if let Some(dir) = self.file_path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match serde_json::to_string(&entry) {
                Ok(line) => {
                    match OpenOptions::new().create(true).append(true).open(&self.file_path) {
                        Ok(mut f) => {
                            if let Err(err) = writeln!(f, "{line}") {
                                warn!(error = %err, path = %self.file_path.display(), "履歴ファイルへの追記に失敗しました");
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, path = %self.file_path.display(), "履歴ファイルのオープンに失敗しました");
                        }
                    }
                }
                Err(err) => {
                    warn!(error = %err, "履歴エントリのシリアライズに失敗しました");
                }
            }
        }

        let _ = self.tx.send(entry);
    }

    pub fn get_recent(&self, max_count: usize) -> Vec<HistoryEntry> {
        if max_count == 0 {
            return Vec::new();
        }
        let cache = self.recent_cache.read().expect("History cache lock poisoned");
        cache.iter().take(max_count).cloned().collect()
    }

    pub async fn prune_expired(&self, retention_days: i64, now_utc: DateTime<Utc>) {
        if retention_days <= 0 {
            return;
        }
        let cutoff = now_utc - Duration::days(retention_days);

        let _guard = self.io_gate.lock().await;
        if !self.file_path.exists() {
            return;
        }

        let file = match File::open(&self.file_path) {
            Ok(f) => f,
            Err(err) => {
                warn!(error = %err, path = %self.file_path.display(), "履歴ファイル読み込みに失敗しました");
                return;
            }
        };

        let reader = BufReader::new(file);
        let mut total_lines = 0usize;
        let mut kept_lines = Vec::new();
        let mut kept_entries = Vec::new();

        for line_res in reader.lines() {
            let Ok(line) = line_res else { continue };
            total_lines += 1;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<HistoryEntry>(trimmed) {
                if entry.timestamp >= cutoff {
                    kept_lines.push(line);
                    kept_entries.push(entry);
                }
            }
        }

        if kept_lines.len() != total_lines {
            let tmp_path = self.file_path.with_extension("jsonl.tmp");
            let write_res = (|| -> std::io::Result<()> {
                let mut tmp = File::create(&tmp_path)?;
                for l in &kept_lines {
                    writeln!(tmp, "{l}")?;
                }
                tmp.flush()?;
                Ok(())
            })();

            if let Err(err) = write_res {
                warn!(error = %err, path = %tmp_path.display(), "履歴ファイル一時書き込みに失敗しました");
                return;
            }

            if std::fs::rename(&tmp_path, &self.file_path).is_err() {
                let _ = std::fs::remove_file(&self.file_path);
                if let Err(err) = std::fs::rename(&tmp_path, &self.file_path) {
                    warn!(error = %err, path = %self.file_path.display(), "履歴ファイルの置換に失敗しました");
                    return;
                }
            }

            let mut cache = self.recent_cache.write().expect("History cache lock poisoned");
            cache.clear();
            let start = kept_entries.len().saturating_sub(MAX_IN_MEMORY_ENTRIES);
            for entry in &kept_entries[start..] {
                cache.push_front(entry.clone());
            }
        }
    }

    pub async fn clear(&self) {
        let _guard = self.io_gate.lock().await;
        {
            let mut cache = self.recent_cache.write().expect("History cache lock poisoned");
            cache.clear();
        }
        if self.file_path.exists() {
            let _ = std::fs::remove_file(&self.file_path);
        }
    }

    fn load_initial_cache(path: &Path) -> VecDeque<HistoryEntry> {
        let mut cache = VecDeque::new();
        let Ok(file) = File::open(path) else {
            return cache;
        };

        for line_res in BufReader::new(file).lines() {
            let Ok(line) = line_res else { continue };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<HistoryEntry>(trimmed) {
                cache.push_front(entry);
                while cache.len() > MAX_IN_MEMORY_ENTRIES {
                    cache.pop_back();
                }
            }
        }
        cache
    }
}
