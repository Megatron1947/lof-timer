//! lof-timer 应用入口: 初始化 gpui-kit, 打开主窗口并挂载 AppView.
mod app_view;
mod config;
pub mod radial_progress;
pub mod timer;

use gpui_kit::*;

fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);

        // 窗口尺寸: 旧版 Tauri 写死 380x680, 但在小屏 / 高 DPI (Windows 缩放) 下会超出可视区.
        // 改为按「主显示器可见区域」动态计算 —— 取宽度的 ~45%、高度的 ~62%, 并分别封顶在
        // 380x660 (≈旧版尺寸). 这样窗口永远不会超过屏幕, 同时在常规屏幕上保持接近旧版的观感.
        let (width, height) = {
            let fallback = (px(340.), px(580.));
            match cx.primary_display().map(|d| d.visible_bounds()) {
                Some(vb) if vb.size.width > Pixels::ZERO && vb.size.height > Pixels::ZERO => {
                    // 宽度不超过屏幕的 45%, 高度不超过屏幕的 62%, 且各自封顶在旧版尺寸附近.
                    (
                        min_px(vb.size.width * 0.45, px(380.)),
                        min_px(vb.size.height * 0.62, px(660.)),
                    )
                }
                // 无显示器信息或尺寸为 0 时退回一个稳妥的小尺寸.
                _ => fallback,
            }
        };

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(width, height), cx)),
            ..Default::default()
        };

        // open_window 闭包签名: (window, cx) —— 传入 window 供 AppView::new 构造 SelectState.
        // 0.13.0 起 open_window 异步开窗并返回 Task<Result<...>>; 无需结果时 detach_and_log_err
        // (注意: 丢弃未完成的 Task 会取消开窗请求, 必须显式 detach).
        let task = open_window(options, cx, |window, cx| {
            cx.new(|_cx| app_view::AppView::new(window, _cx))
        });
        task.detach_and_log_err(cx);
    });
}

/// 取两者中较小者 (用于把按屏幕比例算出的尺寸约束在合理上限内).
fn min_px(a: Pixels, b: Pixels) -> Pixels {
    a.min(b)
}
