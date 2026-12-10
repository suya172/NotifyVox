use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

use crate::core::settings::NotifyVoxPaths;

/// %LOCALAPPDATA%\NotifyVox\logs へログを書き出すロガーを初期化する (SPEC §5 / §8)
/// 返却される WorkerGuard は main/setup スコープ全体で保持する必要がある。
pub fn init_logging() -> WorkerGuard {
    let log_dir = NotifyVoxPaths::default_logs_directory();
    let _ = std::fs::create_dir_all(&log_dir);
    prune_old_logs(&log_dir, 3);

    let file_appender = tracing_appender::rolling::daily(&log_dir, "notifyvox.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    // reqwest 等のデバッグ出力で audio_query クエリ文字列 (通知本文) が漏洩しないよう warn 以上に制限
    let filter = EnvFilter::try_new("notifyvox_lib=info,NotifyVox=info,reqwest=warn,hyper=warn,warn")
        .unwrap_or_else(|_| EnvFilter::new("info"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(non_blocking)
        .with_ansi(false)
        .init();

    guard
}

fn prune_old_logs(log_dir: &Path, keep_count: usize) {
    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("notifyvox"))
        })
        .filter_map(|e| {
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((modified, e.path()))
        })
        .collect();

    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, path) in files.into_iter().skip(keep_count) {
        let _ = std::fs::remove_file(path);
    }
}
