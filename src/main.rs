//! lof-timer 应用入口: 初始化 gpui-kit, 打开主窗口并挂载 AppView.
mod app_view;
pub mod radial_progress;

use gpui_kit::*;

fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        // 初始化必须在使用任何组件之前执行 (coding guides: Bootstrap and root ownership).
        init(cx);

        // 窗口尺寸沿用旧版 Tauri 配置 (380x680, 见 main 分支 tauri.conf.json),
        // GPUI 默认窗口为 1536x1095, 直接超出小屏显示区域, 必须显式指定.
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(380.), px(680.)), cx)),
            ..Default::default()
        };

        open_window(options, cx, |_window, cx| cx.new(app_view::AppView::new))
            .expect("打开主窗口失败");
    });
}
