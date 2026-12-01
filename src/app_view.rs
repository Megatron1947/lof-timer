//! 主视图: lof-timer 的根视图, 负责组装各区块 (S1–S8).
//!
//! S1 阶段目标: 只搭静态布局容器 —— 「状态文字 / 环形进度 / 按钮」三区块垂直居中,
//! 设置面板为右侧覆盖抽屉 (对齐旧版 DaisyUI drawer-end); 全部用占位文案验证布局, 暂不接任何状态与事件.

use crate::radial_progress::RadialProgress;
use gpui_kit::component::{ActiveTheme as _, Theme};
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};

/// 主视图 (静态骨架).
pub struct AppView;

impl AppView {
    /// S1 静态骨架不依赖窗口; S6 引入 stateful 组件 (Slider/Select) 时再改为 `new_in(window, cx)`.
    pub fn new(_: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .bg(theme.background)
            .text_color(theme.foreground)
            // 主区: 计时内容占满全宽 (状态文字 / 环形进度 / 按钮, 垂直居中),
            // 对齐旧版 drawer-content 布局; 设置面板以覆盖抽屉形式叠在右侧.
            .child(
                div()
                    .flex_1()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(48.))
                    // S2: 状态文字, 「就绪」大字置于环形上方
                    // (旧版: text-3xl font-medium, 前景色 80% 不透明度).
                    .child(
                        div()
                            .text_3xl()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.foreground.opacity(0.8))
                            .child("就绪"),
                    )
                    // S3/S4: 双层环形进度 + 中心倒计时.
                    // 外圈细环 = 循环总进度 (accent); 内圈粗环 = 当前阶段进度 (primary);
                    // 两圈直径不同形成清晰间隙; 静态值: 内环 75% / 外环 25%;
                    // 尺寸沿用旧版比例 (环形 ≈336px 占满 380 宽窗口, 倒计时 96px).
                    .child(
                        RadialProgress::new(25.)
                            .size(px(372.))
                            .thickness(px(4.))
                            .color(theme.accent)
                            .child(
                                RadialProgress::new(75.)
                                    .size(px(340.))
                                    .thickness(px(20.))
                                    .color(theme.primary)
                                    .child(center_countdown(theme)),
                            ),
                    )
                    // S5: 按钮行, 三个圆形占位.
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(16.))
                            .items_center()
                            .child(circle_placeholder(theme, "重置"))
                            .child(circle_placeholder(theme, "开始/暂停"))
                            .child(circle_placeholder(theme, "设置")),
                    ),
            )
            // 右侧: 设置面板占位 (S6–S8 逐步填充), 旧版宽度 w-80 = 320px,
            // drawer-end 抽屉覆盖主区, 不挤压计时内容.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(320.))
                    .border_l(px(1.))
                    .border_color(theme.border)
                    .items_center()
                    .justify_center()
                    .p(px(16.))
                    .child("设置面板（S6-S8 占位）"),
            )
    }
}

/// S4: 环心倒计时 —— 大号等宽加粗 MM:SS (primary) + 下方 x/y 循环计数 (accent).
/// 静态值, 对齐旧版 `Countdown.vue` (text-8xl font-bold mono / text-4xl accent).
fn center_countdown(theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.))
        // MM:SS, 96px (text-8xl) 等宽加粗.
        .child(
            div()
                .text_size(px(96.))
                .font_weight(FontWeight::BOLD)
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.primary)
                .child("25:00"),
        )
        // x/y 循环计数, 36px (text-4xl).
        .child(
            div()
                .text_size(px(36.))
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.accent)
                .child("1/4"),
        )
}

/// S5 前的圆形按钮占位.
fn circle_placeholder(theme: &Theme, label: &'static str) -> impl IntoElement {
    div()
        .size(px(72.))
        .rounded(px(9999.))
        .border(px(1.))
        .border_color(theme.border)
        .items_center()
        .justify_center()
        .text_sm()
        .child(label)
}
