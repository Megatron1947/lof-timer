//! lof-timer 应用入口：初始化 gpui-kit, 打开主窗口并挂载 AppView.
// Windows GUI 子系统标记 (不显示控制台窗口).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app_view;
mod config;
pub mod radial_progress;
pub mod themes;
pub mod timer;
#[cfg(windows)]
mod win32;

use gpui_kit::*;

// 图标资产修复: IconName 枚举含完整 lucide 目录 (编译期可选全部变体),
// 但运行时嵌入的 assets::Assets 仅含 default-icons.txt 的 106 个默认图标 ——
// FastForward/Contrast 不在其中, 按钮会渲染为空白 (X 同理, 已改用默认的 Close).
// 官方方案 (gpui-kit-assets examples/extra_assets.rs): icon_assets! 宏嵌入额外图标,
// 自定义 AssetSource 先查额外集再回退默认集.
gpui_kit::assets::icon_assets!(ExtraIcons, [FastForward, Contrast]);

struct AppAssets;
impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        let mut paths = assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

fn main() {
    // P2-21 单实例: 重复启动时通知已有实例激活窗口后退出.
    // 非 Windows / Win32 调用失败 → 降级为多实例继续启动 (不阻塞主流程).
    #[cfg(windows)]
    {
        match win32::single_instance::acquire_single_instance() {
            Ok(true) => {}
            Ok(false) => return, // 已有实例在运行, 本进程退出.
            Err(e) => eprintln!("[lof-timer] 单实例检测失败, 降级为多实例: {e}"),
        }
    }

    application().with_assets(AppAssets).run(|cx| {
        init(cx);
        // P3/F8: 注册内置主题 (gpui-kit 仓库 themes/ 目录 36 套, Apache-2.0),
        // 须在 AppView::new 构建主题下拉之前完成.
        themes::register(cx);

        // 窗口尺寸: 旧版 Tauri 写死 380x680, 但在小屏 / 高 DPI (Windows 缩放) 下会超出可视区.
        // 改为按「主显示器可见区域」动态计算 —— 取宽度的 ~45%、高度的 ~62%, 并分别封顶在
        // 372x560. 这样窗口永远不会超过屏幕; 封顶值按内容实际占位收紧 (环外径 316 +
        // 左右边距 ~28 / 状态字+间隙+按钮行 ~462 + 上下边距 ~49), 避免旧版 380x660
        // 下四周留白过多的观感问题.
        let (width, height) = {
            let fallback = (px(372.), px(560.));
            match cx.primary_display().map(|d| d.visible_bounds()) {
                Some(vb) if vb.size.width > Pixels::ZERO && vb.size.height > Pixels::ZERO => {
                    // 宽度不超过屏幕的 45%, 高度不超过屏幕的 62%, 且各自封顶在内容贴合尺寸.
                    (
                        min_px(vb.size.width * 0.45, px(372.)),
                        min_px(vb.size.height * 0.62, px(560.)),
                    )
                }
                // 无显示器信息或尺寸为 0 时退回一个稳妥的小尺寸.
                _ => fallback,
            }
        };

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(width, height), cx)),
            // F11/P2: 透明背景窗口 (对齐旧版 Tauri transparent:true) —— Windows 走 DWM
            // composition attribute (gpui-pre-windows window.rs:936), X11 走 renderer
            // update_transparency (gpui-pre-linux x11/window.rs:301), 均已源码核实.
            // 完整模式根容器仍画不透明主题色, 仅紧凑模式透出桌面 (对齐旧版行为).
            window_background: WindowBackgroundAppearance::Transparent,
            // F11/P2: 对齐旧版 Tauri decorations:false —— 不可调整大小 (去掉 WS_THICKFRAME
            // 边框); gpui-pre-windows Normal kind 本就无 WS_CAPTION, 默认即无边框.
            is_resizable: false,
            // F11/P2: 隐藏系统标题栏. WindowOptions::default() 的 titlebar.appears_transparent
            // 为 false (platform.rs Default impl), 必须显式置 true:
            // Windows 下 hide_title_bar = appears_transparent (gpui-pre-windows window.rs:487),
            // 置 true 后 gpui 接管 WM_NCCALCSIZE 使内容区铺满整窗 (events.rs:785),
            // 且 Drag hitbox 命中测试路径才生效 (events.rs:1005).
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };

        // open_window 闭包签名: (window, cx) —— 传入 window 供 AppView::new 构造 SelectState.
        // 0.13.0 起 open_window 异步开窗并返回 Task<Result<...>>; 无需结果时 detach_and_log_err
        // (注意: 丢弃未完成的 Task 会取消开窗请求, 必须显式 detach).
        // P2-21: 主实例安装 WM_COPYDATA 接收 hook (gpui 主线程消息泵层拦截).
        // P2-20: 同一 hook 兼处理托盘回调消息.
        #[cfg(windows)]
        win32::single_instance::install_copydata_receiver();

        // 不用 gpui_kit::open_window 而直接 cx.open_window + 自建 base::Root:
        // WindowState (RootPlugin) 会无条件给窗口表面画 theme.background
        // (gpui-component root.rs:890 .bg(cx.theme().tokens.background)),
        // 导致紧凑模式「根容器不画背景透出桌面」失效 (实测实机不透明).
        // Root 自身 style 在插件 style 之后 refine (gpui-base root.rs:325-328),
        // 故在此用透明色覆盖表面背景; 完整模式自带 .bg(theme.background)
        // (app_view.rs) 不受影响.
        let task = cx.open_window(options, |window, cx| {
            let view = cx.new(|_cx| app_view::AppView::new(window, _cx));
            // 设计指南 (Overlays): Escape 收起最上层 overlay —— 设置抽屉.
            // observe_keystrokes 在按键解析后触发 (app.rs:2968), detach 后持续生效
            // 直到订阅目标 drop (subscription.rs:275).
            let observer_view = view.clone();
            cx.observe_keystrokes(move |event: &KeystrokeEvent, _, app| {
                if event.keystroke.key == "escape" {
                    observer_view.update(app, |this, ctx| this.close_settings(ctx));
                }
            })
            .detach();

            // P2-20 系统托盘: 注册 gpui 主窗口 HWND (托盘线程据此还原/退出),
            // 再启动独立托盘线程 (隐藏消息窗口 + 消息循环).
            #[cfg(windows)]
            {
                if let Some(hwnd) = win32::hwnd_of(window) {
                    win32::tray::set_main_hwnd(hwnd);
                }
                win32::tray::install();
            }

            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx).bg(Hsla::transparent_black()))
        });
        task.detach_and_log_err(cx);
    });
}

/// 取两者中较小者 (用于把按屏幕比例算出的尺寸约束在合理上限内).
fn min_px(a: Pixels, b: Pixels) -> Pixels {
    a.min(b)
}
