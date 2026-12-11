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

use raw_window_handle::RawWindowHandle;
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

/// P2-21 单实例 (Windows): 命名 Mutex + WM_COPYDATA.
pub mod single_instance {
// ============================================================================
// 机制说明
// ----------------------------------------------------------------------------
// 机制:
//   启动时 CreateMutexW("Global\lof-timer-single-instance"):
//     - ERROR_ALREADY_EXISTS → 已有实例在运行: EnumWindows 按标题前缀 "lof-timer"
//       定位主窗口 (gpui-pre-windows SetWindowTextW 设置动态标题), SendMessageTimeout
//       (WM_COPYDATA) 通知其激活; 当前进程退出.
//     - 否则持有 mutex handle 正常启动 (handle 泄漏到进程结束, OS 自动释放).
//   接收端: gpui 事件循环无 WM_COPYDATA 分发, 故用 SetWindowsHookExW(WH_GETMESSAGE)
//   在消息泵层拦截 —— 收到标记消息后 ShowWindow(SW_RESTORE) + SetForegroundWindow.
//   hook 为线程级 (hMod=0, threadId=0 → 当前线程), 随 gpui 主线程结束自动清理.
//
// 已知限制: 标题匹配依赖动态标题逻辑 (运行中为 "专注中 MM:SS" 等), 故用前缀
// "lof-timer" 兜底所有状态; 极端情况下若定位失败, 第二实例静默退出 (无副作用).
// ============================================================================

use windows::Win32::Foundation::{HWND, LPARAM, TRUE, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, SetForegroundWindow,
    ShowWindow, SW_RESTORE, WM_COPYDATA,
};

/// 命名 Mutex 名称 (Global\ 前缀跨会话可见).
const SINGLE_INSTANCE_MUTEX: &str = "Global\\lof-timer-single-instance";

/// 主窗口标题前缀 —— 与动态标题逻辑保持一致 ("lof-timer" / "专注中 MM:SS" / ...).
pub const WINDOW_TITLE_PREFIX: &str = "lof-timer";

/// WM_COPYDATA 载荷标记 (dwData), 接收端校验用 ('LTMR').
const COPYDATA_MAGIC: usize = 0x4C_54_4D_52;

thread_local! {
    /// EnumWindows 回调收集到的候选窗口 (仅主线程消息泵/hook 访问, thread_local 安全).
    static WINDOW_CANDIDATES: std::cell::RefCell<Vec<HWND>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 尝试获取单实例所有权.
/// - `Ok(true)`: 首个实例, mutex handle 已持有 (调用方须保活至进程结束).
/// - `Ok(false)`: 已有实例运行且已通知其激活, 调用方应立即退出进程.
/// - `Err(e)`: Win32 调用失败, 调用方可降级为多实例继续启动.
pub fn acquire_single_instance() -> windows::core::Result<bool> {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;

    // binitialowner=false: 不抢占已有 owner, 仅检测存在性.
    // &str 不能直接传 PCWSTR 参数 (windows-core 无该 Param impl), 经 HSTRING 转换.
    let name = windows::core::HSTRING::from(SINGLE_INSTANCE_MUTEX);
    let handle = unsafe { CreateMutexW(None, false, &name)? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        notify_existing_instance();
        return Ok(false);
    }
    // 持有 handle (泄漏到进程结束, OS 自动释放 mutex).
    std::mem::forget(handle);
    Ok(true)
}

/// 枚举顶层窗口定位 lof-timer 主窗口并发送 WM_COPYDATA.
fn notify_existing_instance() {
    collect_top_windows();
    let candidates: Vec<HWND> = WINDOW_CANDIDATES.with(|c| c.borrow().clone());
    for hwnd in candidates.iter().copied() {
        if !is_lof_timer_window(hwnd) {
            continue;
        }
        let cds = COPYDATASTRUCT {
            dwData: COPYDATA_MAGIC,
            cbData: 0,
            lpData: std::ptr::null_mut(),
        };
        // SMTO_ABORTIFHUNG: 目标无响应时不阻塞本进程.
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SendMessageTimeoutW(
                hwnd,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM((&cds as *const COPYDATASTRUCT).cast::<core::ffi::c_void>() as isize),
                windows::Win32::UI::WindowsAndMessaging::SMTO_ABORTIFHUNG,
                1000,
                None,
            );
        }
    }
}

/// EnumWindows 回调: 收集可见顶层窗口到 WINDOW_CANDIDATES.
unsafe extern "system" fn enum_collect_windows(hwnd: HWND, _lparam: LPARAM) -> windows::core::BOOL {
    unsafe {
        if IsWindowVisible(hwnd).as_bool() {
            WINDOW_CANDIDATES.with(|c| c.borrow_mut().push(hwnd));
        }
    }
    TRUE
}

/// 刷新候选窗口列表 (清空后重新枚举).
fn collect_top_windows() {
    WINDOW_CANDIDATES.with(|c| c.borrow_mut().clear());
    let _ = unsafe { EnumWindows(Some(enum_collect_windows), LPARAM(0)) };
}

/// 判断窗口标题是否以 "lof-timer" 开头 (覆盖所有动态标题状态).
fn is_lof_timer_window(hwnd: HWND) -> bool {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return false;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return false;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize]);
        title.starts_with(WINDOW_TITLE_PREFIX)
    }
}

/// 安装 WM_COPYDATA 接收 hook (主实例调用一次, 须在 gpui 主线程).
/// 收到标记消息后激活自身窗口. hook handle 泄漏到进程结束.
pub fn install_copydata_receiver() {
    use windows::Win32::UI::WindowsAndMessaging::{
        HHOOK, MSG, SetWindowsHookExW, WH_GETMESSAGE,
    };

    use windows::Win32::Foundation::LRESULT;

    unsafe extern "system" fn get_message_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // code >= 0: HC_ACTION (消息到达).
        if code >= 0 && lparam.0 != 0 {
            let msg = unsafe { &*(lparam.0 as *const MSG) };
            if msg.message == WM_COPYDATA && msg.lParam.0 != 0 {
                let cds = unsafe { &*(msg.lParam.0 as *const COPYDATASTRUCT) };
                if cds.dwData == COPYDATA_MAGIC {
                    activate_self_window();
                    return LRESULT(1); // 吞掉消息, 不再派发.
                }
            }
        }
        // CallNextHookEx: chain=NULL (线程级 hook).
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::CallNextHookEx(None, code, wparam, lparam)
        }
    }

    let hook: HHOOK = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(get_message_proc), None, 0) }
        .unwrap_or_default();
    std::mem::forget(hook);
}

/// 激活自身主窗口: 枚举本进程顶层 lof-timer 窗口并置顶.
fn activate_self_window() {
    collect_top_windows();
    let candidates: Vec<HWND> = WINDOW_CANDIDATES.with(|c| c.borrow().clone());
    for hwnd in candidates.iter().copied() {
        if is_lof_timer_window(hwnd) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            break;
        }
    }
}
}
