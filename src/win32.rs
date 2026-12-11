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

// F11: Win11 默认窗口框架隐藏 (边框 + 非客户区渲染/关闭按钮区域).
#[cfg(windows)]
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
    DwmSetWindowAttribute,
};

/// 从 gpui Window 提取 Win32 HWND; 非 Windows/取不到时返回 None (调用方静默降级).
pub fn hwnd_of(window: &gpui_kit::Window) -> Option<HWND> {
    // HasWindowHandle trait method 返回 Result<WindowHandle, HandleError>
    let handle =
        <gpui_kit::Window as raw_window_handle::HasWindowHandle>::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// F11: 隐藏 Win11 默认窗口框架 (边框 + 非客户区渲染/关闭按钮区域).
///
/// gpui-pre-windows 仅对 `WindowKind::PopUp` 调 `hide_dwm_border`
/// (window.rs:584-586), Normal kind 窗口会被 Win11 画上默认框架:
/// - 活动态系统强调色边框 (蓝边)
/// - 顶部残留标题栏区域 + 右上角关闭按钮 (红×/灰块)
///
/// 本函数两步去框:
/// 1. `DWMWA_NCRENDERING_POLICY = DWMNCRP_DISABLED`: 禁用非客户区渲染,
///    去掉整个 DWM 框架 (含关闭按钮区域). 这是主修复.
/// 2. `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`: 显式去边框色 (对齐
///    gpui-pre-windows window.rs:1655-1670 对 PopUp 的处理, 双保险).
///
/// ⚠️ 两个 attribute 均需 Win11 (build 22000+); 低版本静默跳过.
pub fn hide_dwm_border(hwnd: HWND) {
    #[cfg(windows)]
    {
        unsafe {
            // 1. 禁用非客户区渲染 (去框架 + 关闭按钮区域).
            let policy = DWMNCRP_DISABLED;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                &policy as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&policy) as u32,
            );
            // 2. 去边框色 (与 gpui-pre-windows hide_dwm_border 同构).
            let color = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &color as *const u32 as *const core::ffi::c_void,
                std::mem::size_of_val(&color) as u32,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

/// F9: 切换「置顶 + 隐藏任务栏」—— 精简模式开启, 完整模式关闭.
/// `topmost=true`: HWND_TOPMOST + WS_EX_TOOLWINDOW (去 WS_EX_APPWINDOW);
/// `topmost=false`: HWND_NOTOPMOST + 去 WS_EX_TOOLWINDOW (恢复普通应用窗口).
pub fn set_compact_chrome(hwnd: HWND, topmost: bool) {
    // F11: 无论精简/完整模式都去框 (Win11 Normal kind 默认有边框).
    hide_dwm_border(hwnd);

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
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, SW_RESTORE,
        SetForegroundWindow, ShowWindow, WM_COPYDATA,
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
        // HANDLE 是 Copy 类型, mem::forget 无意义; let _ = 显式丢弃.
        let _ = handle;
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
    unsafe extern "system" fn enum_collect_windows(
        hwnd: HWND,
        _lparam: LPARAM,
    ) -> windows::core::BOOL {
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
                // P2-21 单实例: WM_COPYDATA 激活通知.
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

        let hook: HHOOK =
            unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(get_message_proc), None, 0) }
                .unwrap_or_default();
        // HHOOK 是 Copy 类型, mem::forget 无意义; let _ = 显式丢弃.
        let _ = hook;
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

/// P2-20 系统托盘 (Windows): Shell_NotifyIcon + 右键菜单「退出」+ 双击还原.
///
/// 架构: 专用隐藏消息窗口 + 独立线程消息循环.
/// - Shell_NotifyIconW 回调消息 (WM_USER+n) PostMessage 到隐藏窗口;
/// - TrackPopupMenu 的 WM_COMMAND 也派发到该窗口队列;
/// - 独立线程跑标准 GetMessage/Translate/Dispatch 循环, WndProc 处理两类消息.
///
/// 关键: gpui 主窗口 HWND 由主线程在 open_window 后注册 (set_main_hwnd),
/// 托盘线程通过它定位并还原/退出主应用 —— 不能 ShowWindow 隐藏窗口自身
/// (那会让任务栏出现幽灵实例, 且 PostQuitMessage 只结束托盘线程).
pub mod tray {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetCursorPos, GetMessageW, HMENU, MF_STRING, MSG, PostMessageW,
        PostQuitMessage, RegisterClassExW, SW_RESTORE, SetForegroundWindow, ShowWindow,
        TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY,
        WM_LBUTTONDBLCLK, WM_RBUTTONUP, WM_USER, WNDCLASSEXW, WS_POPUP,
    };

    /// 托盘图标 ID.
    const TRAY_ID: u32 = 1;
    /// 「退出」菜单项命令 ID.
    const MENU_EXIT: usize = 1001;
    /// tooltip 文案 (对齐旧版 Tauri tray tooltip).
    const TOOLTIP: &str = "lof-timer";

    thread_local! {
        /// 托盘回调消息 ID (WM_USER + n).
        static TRAY_CALLBACK_MSG: u32 = WM_USER + 100;
        /// 隐藏消息窗口 HWND.
        static TRAY_HWND: std::cell::Cell<Option<HWND>> = const { std::cell::Cell::new(None) };
    }

    /// gpui 主窗口 HWND (主线程注册, 托盘线程读取).
    static MAIN_HWND: std::sync::atomic::AtomicPtr<std::ffi::c_void> =
        std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

    /// 主线程在 open_window 后调用, 注册 gpui 主窗口 HWND.
    pub fn set_main_hwnd(hwnd: HWND) {
        MAIN_HWND.store(
            hwnd.0 as *mut std::ffi::c_void,
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    /// 获取 gpui 主窗口 HWND (托盘线程调用).
    fn main_hwnd() -> Option<HWND> {
        let p = MAIN_HWND.load(std::sync::atomic::Ordering::Relaxed);
        if p.is_null() {
            None
        } else {
            Some(HWND(p as *mut _))
        }
    }

    /// 安装系统托盘图标 (在独立线程调用, 内部启动消息循环).
    pub fn install() {
        std::thread::Builder::new()
            .name("lof-tray".into())
            .spawn(|| unsafe { tray_thread_main() })
            .expect("spawn tray thread");
    }

    /// 托盘线程主函数: 注册窗口类 → 创建隐藏窗口 → Shell_NotifyIcon → 消息循环.
    unsafe fn tray_thread_main() {
        // 1. 注册窗口类 (WndProc 处理托盘回调 + 菜单命令).
        // Rust 2024: unsafe fn 体内调用 unsafe 函数需显式 unsafe {}.
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: windows::Win32::Foundation::HINSTANCE(
                unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }
                    .map(|h| h.0 as *mut core::ffi::c_void)
                    .unwrap_or(std::ptr::null_mut()),
            ),
            lpszClassName: class_name_pcwstr(),
            ..Default::default()
        };
        let class_atom = unsafe { RegisterClassExW(&wc) };
        if class_atom == 0 {
            eprintln!("[lof-timer] 托盘窗口类注册失败");
            return;
        }

        // 2. 创建隐藏消息窗口 (WS_POPUP, 不 ShowWindow → 任务栏不可见).
        let hwnd = unsafe {
            CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                class_name_pcwstr(),
                null_pcwstr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(wc.hInstance),
                None,
            )
        };
        let hwnd = match hwnd {
            Ok(h) => h,
            Err(e) => {
                eprintln!("[lof-timer] 托盘隐藏窗口创建失败: {e}");
                return;
            }
        };
        TRAY_HWND.with(|h| h.set(Some(hwnd)));

        // 3. 添加托盘图标.
        let tip: [u16; 128] = {
            let mut buf = [0u16; 128];
            for (i, c) in TOOLTIP.encode_utf16().take(127).enumerate() {
                buf[i] = c;
            }
            buf
        };
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY_CALLBACK_MSG.with(|m| *m),
            hIcon: load_app_icon(),
            szTip: tip,
            ..Default::default()
        };
        if !unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool() {
            eprintln!("[lof-timer] Shell_NotifyIconW(NIM_ADD) 失败");
            return;
        }

        // 4. 标准消息循环 (GetMessage/Translate/Dispatch).
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // 5. 循环结束 (WM_QUIT): 清理托盘图标 + 销毁窗口.
        remove_tray_icon(hwnd);
        let _ = unsafe { DestroyWindow(hwnd) };
    }

    /// WndProc: 处理托盘回调消息 + 菜单命令 + 销毁.
    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        let callback = TRAY_CALLBACK_MSG.with(|m| *m);
        match msg {
            m if m == callback => {
                // lParam 低位为鼠标事件.
                let event = (lparam.0 & 0xFFFF) as u32;
                match event {
                    WM_LBUTTONDBLCLK => restore_main_window(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_context_menu(hwnd),
                    _ => {}
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as usize;
                if id == MENU_EXIT {
                    exit_main_app();
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_DESTROY => {
                remove_tray_icon(hwnd);
                windows::Win32::Foundation::LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    /// 加载应用图标 (IDI_APPLICATION 兜底; 后续可嵌入自定义 .ico).
    fn load_app_icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
        use windows::Win32::UI::WindowsAndMessaging::{IDI_APPLICATION, LoadIconW};
        unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() }
    }

    /// 还原并聚焦 gpui 主窗口 (双击托盘触发).
    fn restore_main_window() {
        if let Some(hwnd) = main_hwnd() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    /// 退出主应用: PostQuitMessage 到 gpui 主线程消息队列 (结束事件循环).
    fn exit_main_app() {
        if let Some(hwnd) = main_hwnd() {
            unsafe {
                // WM_CLOSE 让 gpui 走正常关闭流程; 兜底再 PostQuitMessage.
                let _ = PostMessageW(
                    Some(hwnd),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        } else {
            // 主窗口未注册 (异常): 直接结束托盘线程.
            unsafe { PostQuitMessage(0) };
        }
    }

    /// 在光标位置弹出托盘右键菜单 (含「退出」).
    fn show_context_menu(hwnd: HWND) {
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return;
            }
            let menu: HMENU = match CreatePopupMenu() {
                Ok(m) => m,
                Err(_) => return,
            };
            let label = windows::core::HSTRING::from("退出");
            if AppendMenuW(menu, MF_STRING, MENU_EXIT, &label).is_err() {
                let _ = DestroyMenu(menu);
                return;
            }
            // 前台窗口需先激活, 否则菜单点击外部不消失 (Win32 经典坑).
            let _ = SetForegroundWindow(hwnd);

            let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, None, hwnd, None);
            // 通知系统菜单关闭状态已结束.
            let _ = PostMessageW(
                Some(hwnd),
                windows::Win32::UI::WindowsAndMessaging::WM_NULL,
                WPARAM(0),
                LPARAM(0),
            );

            let _ = DestroyMenu(menu);
        }
    }

    /// 移除托盘图标.
    fn remove_tray_icon(hwnd: HWND) {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ID,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(windows::Win32::UI::Shell::NIM_DELETE, &nid);
        }
    }

    /// PCWSTR 包装 (UTF-16 NUL 结尾, 由 &str 转换).
    fn class_name_pcwstr() -> windows::core::PCWSTR {
        let h = windows::core::HSTRING::from("lof-timer-tray-msg");
        // HSTRING Deref<[u16]>, from_wide 写入时已在末尾补 NUL.
        windows::core::PCWSTR::from_raw(h.as_ptr())
    }

    /// PCWSTR 包装 (空窗口标题).
    fn null_pcwstr() -> windows::core::PCWSTR {
        windows::core::PCWSTR(std::ptr::null())
    }
}

/// P1-8 开机自启 (Windows): HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
///
/// - set_auto_start(true): 写入 exe 路径 (带引号, 防路径含空格).
/// - set_auto_start(false): RegDeleteValueW 删除值.
/// - is_auto_started(): 查询注册表判断是否已配置自启.
pub mod autostart {
    use windows::Win32::Foundation::WIN32_ERROR;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_SZ, RegDeleteValueW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };

    /// 自启注册表子键 (HKCU Run).
    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    /// 自启值名.
    const VALUE_NAME: &str = "lof-timer";

    /// PCWSTR 包装 (&str → UTF-16 NUL 结尾).
    fn pcwstr(s: &str) -> windows::core::PCWSTR {
        let h = windows::core::HSTRING::from(s);
        // PCWSTR::from_raw 在 windows-core 0.62 中是 safe fn, 无需 unsafe 块.
        windows::core::PCWSTR::from_raw(h.as_ptr())
    }

    /// 获取当前 exe 完整路径 (带引号).
    fn current_exe_path() -> Option<String> {
        let mut buf = [0u16; 260];
        let len =
            unsafe { windows::Win32::System::LibraryLoader::GetModuleFileNameW(None, &mut buf) };
        if len == 0 || len as usize >= buf.len() {
            return None;
        }
        let path: String = String::from_utf16_lossy(&buf[..len as usize]);
        Some(format!("\"{path}\""))
    }

    /// 打开 HKCU Run 键 (KEY_WRITE).
    fn open_run_key() -> Option<HKEY> {
        let mut hkey = HKEY::default();
        let err = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                pcwstr(RUN_KEY),
                None,
                KEY_WRITE,
                &mut hkey,
            )
        };
        if err == WIN32_ERROR(0) {
            Some(hkey)
        } else {
            None
        }
    }

    /// 设置/取消开机自启. `enable=true` 写入 exe 路径; false 删除值.
    pub fn set_auto_start(enable: bool) -> Result<(), String> {
        if enable {
            let path = current_exe_path().ok_or("无法获取 exe 路径")?;
            let hkey = open_run_key().ok_or("无法打开 Run 注册表键")?;
            // REG_SZ 值: UTF-16 字节序列.
            let data: Vec<u8> = path.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            let err =
                unsafe { RegSetValueExW(hkey, pcwstr(VALUE_NAME), None, REG_SZ, Some(&data)) };
            if err != WIN32_ERROR(0) {
                return Err(format!("RegSetValueExW 失败: {:?}", err));
            }
        } else {
            let hkey = open_run_key().ok_or("无法打开 Run 注册表键")?;
            let err = unsafe { RegDeleteValueW(hkey, pcwstr(VALUE_NAME)) };
            // 值不存在时 ERROR_FILE_NOT_FOUND (2) 也视为成功.
            if err != WIN32_ERROR(0) && err != WIN32_ERROR(2) {
                return Err(format!("RegDeleteValueW 失败: {:?}", err));
            }
        }
        Ok(())
    }

    /// 查询是否已配置开机自启.
    pub fn is_auto_started() -> bool {
        let mut hkey = HKEY::default();
        // KEY_READ = 131079 (只读查询).
        let err = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                pcwstr(RUN_KEY),
                None,
                windows::Win32::System::Registry::REG_SAM_FLAGS(131079),
                &mut hkey,
            )
        };
        if err != WIN32_ERROR(0) {
            return false;
        }
        let mut buf = [0u16; 260];
        let mut size = (buf.len() * 2) as u32;
        let err = unsafe {
            RegQueryValueExW(
                hkey,
                pcwstr(VALUE_NAME),
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut size),
            )
        };
        err == WIN32_ERROR(0)
    }
}
