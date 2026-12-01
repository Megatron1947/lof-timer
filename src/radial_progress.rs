//! 环形进度条 (S3): 单环 + 中心嵌套内容.
//!
//! 通过两层实例组合出「内圈粗 = 当前阶段进度, 外圈细 = 循环总进度」的双层效果,
//! 与旧版 `RadialProgress.vue` (DaisyUI `.radial-progress`) 的 value/size/thickness/color props 语义一致.
//! 绘制原语沿用 gpui-base::plot::shape::{Arc, ArcData} + canvas() + window.paint_path,
//! 即组件库 ProgressCircle 内部同款做法 (填充弧环而非描边).

use gpui_kit::base::StyledExt as _;
use gpui_kit::base::plot::shape::{Arc, ArcData};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, Bounds, Hsla, IntoElement, ParentElement, Pixels, RenderOnce, StyleRefinement,
    Styled, Window, canvas, div, px,
};
use std::f32::consts::TAU;

/// 单环进度条: 0–100 的 value + 固定 thickness(像素) + 颜色 + 中心嵌套内容.
#[derive(IntoElement)]
pub struct RadialProgress {
    value: f32,
    /// 圆环厚度 (物理像素).
    thickness: Pixels,
    color: Option<Hsla>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl RadialProgress {
    pub fn new(value: f32) -> Self {
        Self {
            value: value.clamp(0., 100.),
            thickness: px(8.),
            color: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// 圆环厚度 (物理像素).
    pub fn thickness(mut self, thickness: impl Into<Pixels>) -> Self {
        self.thickness = thickness.into();
        self
    }

    /// 进度颜色; 不设置时回退到主题 accent.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl Styled for RadialProgress {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for RadialProgress {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// 绘制单个弧环 (背景全圆 + 进度弧). `value` 为 0–100.
fn ring_canvas(value: f32, thickness: Pixels, color: Hsla) -> impl IntoElement {
    struct PrepaintState {
        inner_radius: f32,
        outer_radius: f32,
        bounds: Bounds<Pixels>,
    }

    canvas(
        move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
            let side = bounds.size.width.min(bounds.size.height).as_f32();
            let radius = (side - thickness.as_f32()) / 2.;
            PrepaintState {
                inner_radius: radius - thickness.as_f32() / 2.,
                outer_radius: radius + thickness.as_f32() / 2.,
                bounds,
            }
        },
        move |_bounds, prepaint, window: &mut Window, _cx: &mut App| {
            let arc = Arc::new()
                .inner_radius(prepaint.inner_radius)
                .outer_radius(prepaint.outer_radius);

            // 背景全圆 (低不透明度), 与组件库 ProgressCircle 一致.
            arc.paint(
                &ArcData::new(&(), 0, 100., 0., TAU),
                color.opacity(0.2),
                &prepaint.bounds,
                window,
            );

            // 进度弧: 自顶部顺时针扫过 value%.
            if value > 0. {
                let end_angle = (value / 100.) * TAU;
                arc.paint(
                    &ArcData::new(&(), 0, value, 0., end_angle),
                    color,
                    &prepaint.bounds,
                    window,
                );
            }
        },
    )
    // canvas 无固有尺寸, 必须占满父元素 (RadialProgress 根 div) 才能按实际 bounds 画弧.
    .absolute()
    .size_full()
}

impl RenderOnce for RadialProgress {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.theme().accent);

        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .refine_style(&self.style)
            // 背景 + 进度弧环 (absolute, 占满自身尺寸).
            .child(ring_canvas(self.value, self.thickness, color))
            .children(self.children)
    }
}
