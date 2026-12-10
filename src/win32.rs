//! Windows 平台适配层 (F9/F11): 精简模式的「置顶 + 隐藏任务栏」.
//!
//! §7 核实结论: GPUI 无公开的 always-on-top / skip-taskbar API, 需走 HWND + Win32;
//! gpui-pre-windows 建窗时 Normal kind 仅 WS_SYSMENU (无 WS_CAPTION) —— **默认即无边框**
//! (window.rs:504-517), 故 frameless 无需额外处理.
//!
//! HWND 获取路径 (已核实): `gpui::Window` impl `raw_window_handle::HasWindowHandle`
//! (gpui-pre window.rs:8547) → Windows 后端返回 `Win32WindowHandle`
//! (gpui-pre-windows window.rs:607).
//!
//! 样式语义对齐 gpui-pre-windows 的 `WindowKind::PopUp` 建窗参数
//! (`WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, window.rs:502):
//! - 置顶: SetWindowPos(HWND_TOPMOST / HWND_NOTOPMOST)
//! - 隐藏任务栏: 加 WS_EX_TOOLWINDOW + 去 WS_EX_APPWINDOW (与 PopUp 一致)

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WINDOW_EX_STYLE, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};

/// 从 gpui Window 提取 Win32 HWND; 非 Windows/取不到时返回 None (调用方静默降级).
pub fn hwnd_of(window: &gpui_kit::Window) -> Option<HWND> {
    // HasWindowHandle trait method 返回 Result<WindowHandle, HandleError>
    let handle = <gpui_kit::Window as raw_window_handle::HasWindowHandle>::window_handle(window)
        .ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// F9: 切换「置顶 + 隐藏任务栏」—— 精简模式开启, 完整模式关闭.
/// `topmost=true`: HWND_TOPMOST + WS_EX_TOOLWINDOW (去 WS_EX_APPWINDOW);
/// `topmost=false`: HWND_NOTOPMOST + 去 WS_EX_TOOLWINDOW (恢复普通应用窗口).
pub fn set_compact_chrome(hwnd: HWND, topmost: bool) {
    unsafe {
        // 1. 扩展样式: 加/去 TOOLWINDOW, 精简态同时去掉 APPWINDOW (对齐 PopUp kind).
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let mut ex = WINDOW_EX_STYLE(ex as u32);
        if topmost {
            ex.0 |= WS_EX_TOOLWINDOW.0;
            ex.0 &= !WS_EX_APPWINDOW.0;
        } else {
            ex.0 &= !WS_EX_TOOLWINDOW.0;
        }
        // SetWindowPos 不更新样式, 需显式写回 (GWL_EXSTYLE).
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex.0 as isize);

        // 2. Z-order: TOPMOST / NOTOPMOST; NOACTIVATE 避免抢焦点.
        // windows 0.61+ SetWindowPos 第二参数是 Option<HWND>.
        let insert_after = if topmost {
            Some(HWND_TOPMOST)
        } else {
            Some(HWND_NOTOPMOST)
        };
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
