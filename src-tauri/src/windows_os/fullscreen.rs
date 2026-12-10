use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect,
};

use crate::core::filter::FullscreenDetector;

/// Win32 API によりフルスクリーンアプリ（ゲーム・動画全画面等）が実行中かを判定する実装 (SPEC §4.2 F12)
pub struct Win32FullscreenDetector;

impl FullscreenDetector for Win32FullscreenDetector {
    fn is_fullscreen_app_running(&self) -> bool {
        unsafe {
            // Direct3D 排他フルスクリーン等を含む OS 標準判定
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
                    return true;
                }
            }

            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid()
                || hwnd == HWND::default()
                || hwnd == GetDesktopWindow()
                || hwnd == GetShellWindow()
            {
                return false;
            }

            // デスクトップ背景クラス (Progman / WorkerW / Shell_TrayWnd) は除外
            let class_name = get_window_class_name(hwnd);
            if matches!(class_name.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
                return false;
            }

            let mut win_rect = RECT::default();
            if GetWindowRect(hwnd, &mut win_rect).is_err() {
                return false;
            }

            let h_monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if h_monitor.is_invalid() {
                return false;
            }

            let mut mon_info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(h_monitor, &mut mon_info).as_bool() {
                return false;
            }

            win_rect.left <= mon_info.rcMonitor.left
                && win_rect.top <= mon_info.rcMonitor.top
                && win_rect.right >= mon_info.rcMonitor.right
                && win_rect.bottom >= mon_info.rcMonitor.bottom
        }
    }
}

unsafe fn get_window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf);
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}
