//! 主视图: lof-timer 的根视图, 负责组装各区块 (S1–S8).
//!
//! S1–S6 阶段目标: 「状态文字 / 环形进度 / 按钮」三区块垂直居中 + 设置面板右侧覆盖抽屉
//! (对齐旧版 DaisyUI drawer-end). S6 起滑块为真实 stateful 组件, 拖动即时更新当前值展示;
//! S7 起主题下拉接入 Select; P3 起选项由 ThemeRegistry 动态生成,
//! 确认时经 Theme::apply_config 一步装填命名主题 (gpui-component theme/schema.rs:1087);
//! S8 起设置面板补全 2× Switch (自启动/提示音) + 恢复默认按钮 + 版本号;
//! 落盘持久化属于「配置持久化」任务, 此处不处理.
//!
//! 计时任务: AppView 持有 `TimerState` (领域状态归视图拥有, coding guides "State ownership"),
//! tick 用 `cx.spawn` + `background_executor().timer(1s)` 循环实现 (async.md "Periodic Tasks"),
//! Task 句柄存于视图 —— drop 即自动取消 (暂停/重置/结束时置 None).
//!
//! 设置面板联动 (F6/F7): AppView 持有 `AppConfig` 作为落盘单一来源;
//! 滑块 Change 事件 → apply_config clamp + ~500ms 防抖落盘 (§5);
//! 开关/主题/恢复默认 → 立即落盘.
//!
//! F19/P3 骨架屏: 配置加载为异步 (后台线程读盘, 不阻塞首帧), 未就绪时 render()
//! 渲染 Skeleton 占位; 完成后 finish_init 装填真实值并切入真实 UI.

use std::{path::PathBuf, time::Duration};

use crate::config::{self, AppConfig};
use crate::radial_progress::RadialProgress;
use crate::timer::{TimerEvent, TimerState};
#[cfg(windows)]
use crate::win32;
use gpui_kit::assets::IconName;
// F10: Div 的 .id()/.on_hover() 属于 InteractiveElement / StatefulInteractiveElement
// trait (核实 div.rs:802/1352/4219), 需将 trait 带入作用域才能调用.
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, IndexPath, Sizable as _, Theme, ThemeRegistry, WindowExt,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, Size, Styled as _, Subscription, Task,
    Window, div, px,
};
use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};

/// P3/F8: 主题选项由 ThemeRegistry 动态生成 (gpui-kit 自带成套主题, 默认注册
/// Default Light / Default Dark; F8: 不 1:1 复刻 DaisyUI 35 主题).
/// sorted_themes() 排序: is_default 优先 → light 先 dark 后 → 名称字典序 (registry.rs:140).
fn theme_options(cx: &App) -> Vec<SharedString> {
    ThemeRegistry::global(cx)
        .sorted_themes()
        .iter()
        .map(|t| t.name.clone())
        .collect()
}

/// P3/F8: 旧版 (main 分支) 配置主题名迁移映射 —— 旧 schema 存 DaisyUI 风格小写名,
/// 其中 light/dark 对应 gpui-kit 默认主题名; 其余旧值返回 None → 回退默认主题.
fn legacy_theme_alias(name: &str) -> Option<&'static str> {
    match name {
        "light" => Some("Default Light"),
        "dark" => Some("Default Dark"),
        _ => None,
    }
}

/// P3/F8: 按名称切换主题 —— 先精确匹配注册表, 未命中再走旧名别名;
/// Theme::update + apply_config 一步装填 (slot/颜色/字体/radius/mode),
/// edit() 收尾自动 sync_base + refresh_windows (gpui-component theme/mod.rs:318).
/// 返回是否命中 (未命中保持当前主题, 调用方自行兜底).
fn apply_named_theme(name: &str, cx: &mut App) -> bool {
    let registry = ThemeRegistry::global(cx);
    let config = registry
        .themes()
        .get(name)
        .or_else(|| legacy_theme_alias(name).and_then(|alias| registry.themes().get(alias)))
        .cloned();
    let Some(config) = config else {
        return false;
    };
    Theme::update(cx, |theme| theme.apply_config(&config));
    true
}

/// P3/F8: 在选项列表中定位主题名 (精确 → 旧名别名), 未找到返回 None.
fn find_theme_index(names: &[SharedString], name: &str) -> Option<usize> {
    names.iter().position(|n| n.as_ref() == name).or_else(|| {
        legacy_theme_alias(name).and_then(|alias| names.iter().position(|n| n.as_ref() == alias))
    })
}

/// 主视图 (S1–S6: 静态骨架 + 设置面板滑块, S7: 主题下拉, S8: 开关与底部).
pub struct AppView {
    /// S6: 三个滑块的 stateful 状态 —— 由视图持有 Entity, 拖动时组件内部自行 notify 刷新.
    focus_minutes: Entity<SliderState>,
    break_minutes: Entity<SliderState>,
    total_cycles: Entity<SliderState>,
    /// S7/P3: 主题下拉的 SelectState —— 选项由 ThemeRegistry 动态生成 (Vec<SharedString>).
    theme_select: Entity<SelectState<Vec<SharedString>>>,
    /// S7: 主题下拉订阅句柄 —— 保存于视图, 收到 SelectEvent::Confirm 时经 Theme::change 切换主题.
    _theme_subscription: Subscription,
    /// S8: 自启动开关 (受控 Switch 的 checked 来源) —— 静态阶段默认关闭, 落盘属后续配置任务.
    autostart: bool,
    /// S8: 提示音开关 (受控 Switch 的 checked 来源) —— 静态阶段默认开启 (沿用旧版 sound=true).
    sound: bool,
    /// S8: 设置面板开关 —— 默认收起, 点击「设置」按钮切换 (对齐旧版 drawer 交互).
    settings_open: bool,
    /// 计时状态机 (F1/F2) —— 领域状态归视图拥有; tick 由 `_tick_task` 驱动.
    timer: TimerState,
    /// tick 定时任务句柄 —— 存于视图保活; drop 即自动取消 (暂停/重置/结束时置 None).
    _tick_task: Option<Task<()>>,
    /// F7: 当前配置 —— 落盘单一来源; 滑块/开关/主题变更时重建并持久化.
    config: AppConfig,
    /// F7: 配置文件路径 (None = 平台目录不可用, 仅内存运行不落盘).
    config_path: Option<PathBuf>,
    /// 防抖落盘任务句柄 (§5 ~500ms): 每次变更 drop 旧任务重开 —— 即重置计时.
    _save_task: Option<Task<()>>,
    /// 三个滑块的 Change 事件订阅句柄 (coding guides: 订阅句柄保存在属主视图).
    _slider_subscriptions: Vec<Subscription>,
    /// P1/E: 窗口句柄 —— tick 任务无 &mut Window, 经 AppContext::update_window
    /// 借出窗口后调 WindowExt::push_notification (应用内通知兑底).
    window_handle: AnyWindowHandle,
    /// F10/P2: 悬停顶栏可见态 —— 默认隐藏, 鼠标移入顶部热区淡入;
    /// v1.0.1 修复沿用旧版策略: 最小化/关闭前先置 false, 防恢复后 hover 残留.
    navbar_hovered: bool,
    /// F19/P3: 配置加载完成标志 —— false 时 render() 渲染骨架屏 (旧版 v-if="!initialized").
    initialized: bool,
    /// F9/P2: 精简模式 —— 窗口 280×135 + 界面仅剩倒计时与悬停顶栏;
    /// 初始值从配置读取 (F7), 切换时立即落盘.
    compact: bool,
    /// F9: 进入精简模式前的正常尺寸 —— 退出时据此恢复 (避免硬编码 main.rs 的动态尺寸).
    normal_size: Option<Size<Pixels>>,
}

/// 滑块对应的配置字段 (F6: 专注/休息/循环).
#[derive(Clone, Copy)]
enum SliderField {
    Focus,
    Break,
    Cycles,
}

impl AppView {
    /// 订阅单个滑块的 Change 事件 (§5/F6):
    /// 写回对应配置字段 → timer.apply_config (clamp / 可能 FINISHED) → ~500ms 防抖落盘.
    fn subscribe_slider(
        cx: &mut Context<Self>,
        state: &Entity<SliderState>,
        field: SliderField,
    ) -> Subscription {
        cx.subscribe(
            state,
            move |this: &mut Self,
                  _: Entity<SliderState>,
                  event: &SliderEvent,
                  cx: &mut Context<Self>| {
                // 只处理 Change (拖动中持续更新); Release 已被其前面的 Change 覆盖.
                let SliderEvent::Change(value) = event else {
                    return;
                };
                let v = value.end().round() as u32; // step 为整数, round 防浮点误差
                this.config = match field {
                    SliderField::Focus => this.config.with_focus_time(v),
                    SliderField::Break => this.config.with_break_time(v),
                    SliderField::Cycles => this.config.with_total_cycles(v),
                };
                // §5: 运行中改配置 → clamp 剩余时间 / 可能立即 FINISHED (停 tick).
                let finished = this.timer.apply_config(
                    this.config.focus_time(),
                    this.config.break_time(),
                    this.config.total_cycles(),
                );
                if finished {
                    // drop Task 取消 tick.
                    this._tick_task = None;
                }
                this.schedule_save(cx);
                cx.notify();
            },
        )
    }
    /// S6: 创建三个 SliderState (取值范围/步进沿用旧版 F7):
    /// 专注 5–60 step5; 休息 5–25 step5; 循环 1–10 —— 初始值从加载的配置读取.
    /// S7: 创建主题 SelectState (THEME_OPTIONS), 选中项从配置读取,
    /// 并订阅 SelectEvent::Confirm, 收到确认时经 Theme::change 切换主题.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F7/F19: 配置路径先行确定; 加载本身异步化 (旧版为 Tauri store IPC 异步加载),
        // 首帧以默认值占位构建视图并渲染骨架屏, 后台读盘完成后 finish_init 装填真实值.
        let config_path = config::config_file_path();
        let defaults = AppConfig::default();

        let focus_minutes = cx.new(|_| {
            SliderState::new()
                .min(5.)
                .max(60.)
                .step(5.)
                .default_value(defaults.focus_time() as f32)
        });
        let break_minutes = cx.new(|_| {
            SliderState::new()
                .min(5.)
                .max(25.)
                .step(5.)
                .default_value(defaults.break_time() as f32)
        });
        let total_cycles = cx.new(|_cx| {
            SliderState::new()
                .min(1.)
                .max(10.)
                .default_value(defaults.total_cycles() as f32)
        });

        // S7/P3: 主题下拉 —— 选项由 ThemeRegistry 动态生成; 首帧选中默认项,
        // 持久化主题在 finish_init 中装填 (旧名 light/dark 经别名迁移).
        // 实体创建走 cx.new (闭包内 cx 为 &mut Context<SelectState>), window 由本函数参数捕获传入
        // (对齐 gpui-kit open_window 内部 base::Root::new 的创建模式).
        let theme_names = theme_options(cx);
        let theme_index = find_theme_index(&theme_names, defaults.theme()).unwrap_or(0);
        let theme_select = cx
            .new(|cx| SelectState::new(theme_names, Some(IndexPath::new(theme_index)), window, cx));
        // S7/F8: 订阅 SelectEvent::Confirm —— 确认时持久化主题选择并立即切换 (旧版 setTheme 语义).
        // window 已被上面的闭包 move, 故改用不带 window 的 cx.subscribe;
        // 回调签名: (&mut Self, Entity<Emitter>, &Evt, &mut Context<Self>), 主题切换不需要 window.
        let _theme_subscription = cx.subscribe(
            &theme_select,
            |this: &mut Self,
             _: Entity<SelectState<Vec<SharedString>>>,
             _: &SelectEvent<Vec<SharedString>>,
             cx| {
                // 以选中值为准 (而非当前主题推断), 持久化后立即切换.
                let selected = this
                    .theme_select
                    .read(cx)
                    .selected_value()
                    .cloned()
                    .unwrap_or_default();
                this.config = this.config.with_theme(selected.to_string());
                this.persist(); // F7: 主题选择立即落盘.
                apply_named_theme(&selected, cx);
                cx.notify();
            },
        );

        // 设置面板联动: 订阅三个滑块的 Change 事件 → 更新计时器 (clamp) + 防抖落盘 (§5).
        let _slider_subscriptions = vec![
            Self::subscribe_slider(cx, &focus_minutes, SliderField::Focus),
            Self::subscribe_slider(cx, &break_minutes, SliderField::Break),
            Self::subscribe_slider(cx, &total_cycles, SliderField::Cycles),
        ];

        // F19/P3: 首帧以默认值占位构建 (骨架屏覆盖, 用户不可见真实控件),
        // 配置加载完成后由 finish_init 装填真实值.
        let this = Self {
            focus_minutes,
            break_minutes,
            total_cycles,
            theme_select,
            _theme_subscription,
            // S8/F7: 开关初始占位默认值 (自启动关/提示音开), finish_init 装填配置值.
            autostart: defaults.auto_start(),
            sound: defaults.sound(),
            // S8: 设置面板默认收起, 点击「设置」按钮再打开.
            settings_open: false,
            // 计时状态机以默认值占位; finish_init 经 apply_config 装填配置值
            // (READY 态仅更新分母, start() 置满剩余时间).
            timer: TimerState::new(
                defaults.focus_time(),
                defaults.break_time(),
                defaults.total_cycles(),
            ),
            _tick_task: None,
            config: defaults,
            config_path,
            _save_task: None,
            _slider_subscriptions,
            window_handle: window.window_handle(),
            navbar_hovered: false,
            // F9: 精简态在 finish_init 中按配置收缩 (骨架屏阶段统一完整模式布局,
            // 对齐旧版 —— compact 同样来自异步加载的配置).
            compact: false,
            normal_size: None,
            initialized: false,
        };

        // F19/P3: 异步配置加载 —— 后台线程读盘 (不阻塞首帧渲染), 完成后借出窗口装填.
        // detach(): 一次性任务, drop 句柄不取消 (对齐 Task::detach 语义, scheduler executor.rs:610).
        let path = this.config_path.clone();
        let handle = this.window_handle;
        cx.spawn(async move |this, cx| {
            let config = match path {
                Some(path) => {
                    cx.background_executor()
                        .spawn(async move { config::load(&path) })
                        .await
                }
                None => AppConfig::default(),
            };
            // 滑块/下拉 set_value 与紧凑收缩均需 &mut Window —— 经 update_window 借出真实窗口
            // (AppContext::update_window, gpui-pre app/context.rs:802); 窗口已关闭则静默跳过.
            let _ = cx.update_window(handle, |_view, window, app| {
                let _ = this.update(app, |this, ctx| this.finish_init(config, window, ctx));
            });
        })
        .detach();
        this
    }

    /// F19/P3: 配置加载完成 —— 装填全部控件真实值并切入真实 UI.
    /// window 由调用方 (init 任务) 经 update_window 借出; 滑块/下拉 set_value 需要 &mut Window.
    fn finish_init(&mut self, config: AppConfig, window: &mut Window, cx: &mut Context<Self>) {
        // 滑块回配置值 (set_value 不发 Change 事件, 无回调回环).
        self.focus_minutes.update(cx, |s, cx| {
            s.set_value(config.focus_time() as f32, window, cx)
        });
        self.break_minutes.update(cx, |s, cx| {
            s.set_value(config.break_time() as f32, window, cx)
        });
        self.total_cycles.update(cx, |s, cx| {
            s.set_value(config.total_cycles() as f32, window, cx)
        });

        // 主题下拉回配置项 + 应用持久化主题 (旧名经别名迁移; 未命中保持默认 Light).
        let names = theme_options(cx);
        let theme_index = find_theme_index(&names, config.theme());
        self.theme_select.update(cx, |s, cx| {
            s.set_selected_index(theme_index.map(IndexPath::new), window, cx);
        });
        apply_named_theme(config.theme(), cx);

        // 开关回配置值 (受控 Switch 的 checked 来源).
        // P1-8: autostart 以系统注册表实际状态为准 (AGENTS.md §8), 配置值仅兜底.
        #[cfg(windows)]
        {
            let sys = win32::autostart::is_auto_started();
            self.autostart = if config.auto_start() != sys {
                sys
            } else {
                config.auto_start()
            };
        }
        #[cfg(not(windows))]
        {
            self.autostart = config.auto_start();
        }
        self.sound = config.sound();

        // 计时器装填配置值 (READY 态: apply_config 仅更新分母, start() 置满剩余时间).
        self.timer.apply_config(
            config.focus_time(),
            config.break_time(),
            config.total_cycles(),
        );

        // F11: Win11 Normal kind 窗口默认有系统边框 (活动态蓝边), gpui-pre-windows
        // 仅对 PopUp kind 去框 (window.rs:584-586). 此处无条件调一次 hide_dwm_border,
        // 覆盖「完整模式启动」场景 (compact=false 时不会走下方 set_compact_chrome);
        // 精简分支的 set_compact_chrome 内部也会再调, 幂等无副作用.
        #[cfg(windows)]
        if let Some(hwnd) = win32::hwnd_of(window) {
            win32::hide_dwm_border(hwnd);
        }

        // F9: 精简持久化 → 立即收缩 + 置顶/隐藏任务栏 (Windows-only, 其他平台静默降级);
        // 旧版 watch(compact) 非 immediate 存在启动缺口, 新版修正.
        if config.compact() {
            self.compact = true;
            self.normal_size = Some(window.bounds().size);
            let sf = window.scale_factor();
            window.resize(Size {
                width: px(280.) * sf,
                height: px(135.) * sf,
            });
            #[cfg(windows)]
            if let Some(hwnd) = win32::hwnd_of(window) {
                win32::set_compact_chrome(hwnd, true);
            }
        }

        // F7/F19: 记录配置并切入真实 UI (加载不回写磁盘, 对齐旧版).
        self.config = config;
        self.initialized = true;
        cx.notify();
    }

    /// P1/E: 应用内通知兑底 (§5 文案逐字; 失败静默降级仅日志, 对齐旧版 catch→console.error).
    fn notify(&self, title: &str, message: &str, cx: &mut Context<Self>) {
        let note = Notification::new().title(title).message(message);
        // tick 任务侧无 &mut Window —— 经 AppContext::update_window (gpui-pre app/context.rs)
        // 从句柄借出窗口; 失败 (窗口已关闭等) 仅日志.
        if let Err(e) = cx.update_window(self.window_handle, |_view, window, cx| {
            window.push_notification(note, cx);
        }) {
            eprintln!("[lof-timer] 推送应用内通知失败: {e}");
        }
    }

    /// 持久化当前配置到磁盘 (失败仅日志, 对齐旧版 catch→console.error).
    fn persist(&self) {
        let Some(path) = &self.config_path else {
            return;
        };
        if let Err(e) = config::save(&self.config, path) {
            eprintln!("[lof-timer] 保存配置失败: {e}");
        }
    }

    /// §5 防抖落盘 (~500ms): drop 旧任务重开新任务 —— 每次变更重置计时器,
    /// 拖动过程中不频繁写盘, 停止操作 500ms 后落盘一次.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self._save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            this.update(cx, |this, _| this.persist()).ok();
        }));
    }

    /// 设计指南 (Overlays): Escape 收起最上层 overlay —— 设置抽屉.
    /// 由 main.rs 的 observe_keystrokes 回调经 Entity::update 调用.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_open && !self.compact {
            self.settings_open = false;
            cx.notify();
        }
    }

    /// 恢复默认 (F6/F7, 对齐旧版 resetConfig): 配置回默认值并立即落盘;
    /// 滑块/主题/开关回默认; 计时器走 apply_config clamp 语义 (不清空运行时状态).
    fn restore_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = AppConfig::default();
        self.config = defaults.clone();

        // 滑块回默认值 (set_value 不发 Change 事件, 无回调回环).
        self.focus_minutes.update(cx, |s, cx| {
            s.set_value(defaults.focus_time() as f32, window, cx)
        });
        self.break_minutes.update(cx, |s, cx| {
            s.set_value(defaults.break_time() as f32, window, cx)
        });
        self.total_cycles.update(cx, |s, cx| {
            s.set_value(defaults.total_cycles() as f32, window, cx)
        });

        // 主题回默认 (defaults.theme()="light" → 别名迁移 Default Light;
        // set_selected_index 不触发 Confirm, 故显式应用, 幂等).
        let names = theme_options(cx);
        let theme_index = find_theme_index(&names, defaults.theme());
        self.theme_select.update(cx, |s, cx| {
            s.set_selected_index(theme_index.map(IndexPath::new), window, cx);
        });
        apply_named_theme(defaults.theme(), cx);

        // 开关回默认 (恢复默认设置: autostart 同步取消注册表自启).
        #[cfg(windows)]
        {
            let _ = win32::autostart::set_auto_start(false);
            self.autostart = false;
        }
        #[cfg(not(windows))]
        {
            self.autostart = defaults.auto_start();
        }
        self.sound = defaults.sound();

        // 计时器: 旧版 resetConfig 走 updateConfig clamp 语义 (不清空运行时状态).
        let finished = self.timer.apply_config(
            defaults.focus_time(),
            defaults.break_time(),
            defaults.total_cycles(),
        );
        if finished {
            // drop Task 取消 tick (§5: 循环数调到小于已完成数 → 立即停止).
            self._tick_task = None;
        }

        self.persist(); // 恢复默认立即落盘.
        cx.notify();
    }

    /// 开始/暂停切换 (F3): 运行中→暂停并取消 tick; 否则 start 并按需拉起 tick 任务.
    fn toggle_start_pause(&mut self, cx: &mut Context<Self>) {
        if self.timer.is_running() {
            self.timer.pause();
            // drop Task 即自动取消定时循环 (async.md "Task Cancellation").
            self._tick_task = None;
        } else {
            self.timer.start();
            if self.timer.is_running() && self._tick_task.is_none() {
                self.spawn_tick(cx);
            }
        }
        cx.notify();
    }

    /// 重置 (F3): 回到就绪, 取消 tick.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.timer.reset();
        self._tick_task = None;
        cx.notify();
    }

    /// F9/P2: 切换精简模式 —— 窗口 380×680(动态) ⇄ 280×135 + 界面仅剩倒计时与悬停顶栏.
    /// API 核实: Window::resize(Size<Pixels>) (window.rs:3515), Pixels 为物理像素,
    /// 故紧凑尺寸需乘 scale_factor; 正常尺寸取进入前 window.bounds() 快照而非硬编码
    /// (main.rs 按显示器动态计算). 置顶/隐藏任务栏属 Windows-only HWND 路线, 待后续提交.
    fn toggle_compact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.compact {
            // 进入精简: 快照正常尺寸后收缩.
            self.normal_size = Some(window.bounds().size);
            let sf = window.scale_factor();
            window.resize(Size {
                width: px(280.) * sf,
                height: px(135.) * sf,
            });
        } else if let Some(size) = self.normal_size.take() {
            // 退出精简: 恢复快照尺寸.
            window.resize(size);
        }
        // F9: 置顶 + 隐藏任务栏随模式切换 (Windows-only HWND 路线, §7;
        // 其他平台无此 API, 静默降级).
        #[cfg(windows)]
        if let Some(hwnd) = win32::hwnd_of(window) {
            win32::set_compact_chrome(hwnd, !self.compact);
        }
        self.compact = !self.compact;
        // F7/F9: compact 属开关类设置, 立即落盘 (§5).
        self.config = self.config.with_compact(self.compact);
        self.persist();
        cx.notify();
    }

    /// 拉起每秒 tick 任务 (async.md "Periodic Tasks" 模式):
    /// UI 线程前台循环, 每秒唤醒一次更新 TimerState 并 notify; 非运行态自动退出.
    fn spawn_tick(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(TimerState::TICK_INTERVAL)
                    .await;

                // 实体已释放或任务被取消时 update 返回 Err → 退出循环.
                let keep_going = this
                    .update(cx, |this: &mut Self, cx| {
                        let event = this.timer.tick();
                        // P1/E: 应用内通知兑底 (§5 文案逐字); OS Toast/提示音属后续任务.
                        match event {
                            TimerEvent::FocusEnd => this.notify("专注时间结束", "开始休息 ~", cx),
                            TimerEvent::BreakEnd => this.notify("休息时间结束", "开始专注 ~", cx),
                            TimerEvent::AllFinished => {
                                this.notify("所有循环完成", "恭喜完成专注~", cx)
                            }
                            TimerEvent::None => {}
                        }
                        cx.notify();
                        this.timer.is_running()
                    })
                    .unwrap_or(false);

                if !keep_going {
                    break;
                }
            }
        });
        self._tick_task = Some(task);
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // F12/P2: 动态窗口标题 (§5 规则) —— 每次渲染同步 (tick/交互均经 notify
        // 触发重渲); SetWindowText 同值开销可忽略, 无需缓存去重.
        window.set_window_title(&self.timer.window_title());

        // F16: 应用内通知定位修正 —— gpui-component 默认边距按「有系统标题栏」
        // 设计 (top = TITLE_BAR_HEIGHT(34px) + 16px, notification.rs:569),
        // 且默认宽 382px 超出本窗口宽度导致左侧溢出裁切;
        // 本应用无边框无标题栏 → top 改 16px.
        // 精简模式 (280x135) 另适配: 通知收窄到 248px + 居中放置,
        // 避免右上角锚定后左侧溢出且尽量不遮挡倒计时主体.
        // NotificationSettings 在 ThemeTokens 上为 #[serde(skip)] (mod.rs:220),
        // 不受主题 JSON 覆盖影响, 每次渲染幂等赋值安全.
        let compact = self.compact;
        gpui_kit::component::Theme::update(cx, |theme| {
            theme.notification.margins.top = px(16.);
            theme.notification.width = if compact { px(248.) } else { px(348.) };
            theme.notification.placement = if compact {
                gpui_kit::Anchor::TopCenter
            } else {
                gpui_kit::Anchor::TopRight
            };
        });

        // F19/P3: 配置未加载完成 → 骨架屏占位 (旧版 v-if="!initialized" + DaisyUI skeleton):
        // 状态条 / 圆环 / 三按钮占位, 尺寸对应真实 UI (环外径 280px / 按钮 56px);
        // Skeleton 自带脉冲动画, 颜色取 cx.theme().skeleton (gpui-component skeleton.rs).
        if !self.initialized {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(28.))
                // 状态文字占位 (旧版 h-8 w-24).
                .child(Skeleton::new().w(px(96.)).h(px(32.)))
                // 圆环占位 (旧版 h-80 w-80 rounded-full; 新版环外径 280px).
                .child(Skeleton::new().w(px(316.)).h(px(316.)).rounded(px(9999.)))
                // 按钮行占位 (旧版 3× h-14 w-14 rounded-full gap-4; 新版按钮 56px).
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(16.))
                        .child(Skeleton::new().w(px(56.)).h(px(56.)).rounded(px(9999.)))
                        .child(Skeleton::new().w(px(56.)).h(px(56.)).rounded(px(9999.)))
                        .child(Skeleton::new().w(px(56.)).h(px(56.)).rounded(px(9999.))),
                );
        }

        // 先取出滑块当前值 (不可变读, 立即结束), 再借用主题构建元素;
        // 设置面板/滑块的辅助函数已不再需要 cx, 无借用冲突.
        let focus_value = self.focus_minutes.read(cx).value().end() as u32;
        let break_value = self.break_minutes.read(cx).value().end() as u32;
        let cycles_value = self.total_cycles.read(cx).value().end() as u32;

        // S7: 先取出主题当前选中值 (不可变读), 再用于设置面板主题行展示.
        let theme_value = self
            .theme_select
            .read(cx)
            .selected_value()
            .cloned()
            .unwrap_or_default();
        let theme_name = theme_value.as_ref();

        // S8: 开关当前值 (受控 Switch 的 checked 来源, 拷贝后立即结束对 self 的借用).
        let autostart = self.autostart;
        let sound = self.sound;
        // S8: 开关回调 —— cx.listener 捕获视图实体, 写回字段并 notify
        // (coding guides "State ownership": 受控 toggle, 回调只报告意图, 视图写回并刷新).
        // F7: 开关类设置立即落盘 (§5).
        let on_autostart_change = cx.listener(
            |this: &mut Self, checked: &bool, _: &mut Window, cx: &mut Context<Self>| {
                // P1-8: 同步写 HKCU Run 注册表 (以系统实际状态为准).
                #[cfg(windows)]
                if let Err(e) = win32::autostart::set_auto_start(*checked) {
                    eprintln!("[lof-timer] 开机自启设置失败: {e}");
                }
                this.autostart = *checked;
                this.config = this.config.with_auto_start(*checked);
                this.persist();
                cx.notify();
            },
        );
        let on_sound_change = cx.listener(
            |this: &mut Self, checked: &bool, _: &mut Window, cx: &mut Context<Self>| {
                this.sound = *checked;
                this.config = this.config.with_sound(*checked);
                this.persist();
                cx.notify();
            },
        );

        // F6/F7: 恢复默认按钮回调 —— 全量重置并立即落盘.
        let on_restore_click = cx.listener(
            |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                this.restore_defaults(window, cx);
            },
        );

        let theme = cx.theme();

        // S8: 设置面板展开态 (拷贝后立即结束对 self 的借用).
        let settings_open = self.settings_open;
        // S8: 「设置」按钮回调 —— 受控 toggle, cx.listener 写回视图字段并 notify.
        let on_settings_click = cx.listener(
            |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.settings_open = !this.settings_open;
                cx.notify();
            },
        );

        // S7: 传入视图持有的主题 SelectState 句柄引用 (settings_panel/theme_select_row 读取).
        let theme_select = &self.theme_select;

        // 计时任务: 按钮回调经 cx.listener 写回 timer + tick 任务句柄, 再 notify.
        let on_reset_click = cx.listener(
            |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.reset(cx);
            },
        );
        let on_toggle_click = cx.listener(
            |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.toggle_start_pause(cx);
            },
        );
        // F9: 「切换模式」回调 —— 精简/完整互切 (窗口尺寸 + 界面形态).
        let on_mode_toggle_click = cx.listener(
            |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                this.toggle_compact(window, cx);
            },
        );

        // 计时展示数据 (拷贝出渲染所需值, 立即结束对 self.timer 的借用).
        let status_label = self.timer.status().label();
        let time_text = self.timer.formatted_time();
        let cycle_text = self.timer.cycle_text();
        let phase_progress = self.timer.phase_progress();
        let cycle_progress = self.timer.cycle_progress();
        let running = self.timer.is_running();

        // S5/F18: 按钮行 —— 重置 / 开始(暂停) / [快进: 仅 debug build 且运行中]
        // (对齐旧版 v-if isTimerRunning && devMode; P2 悬停顶栏完成后将移入顶栏)
        // / 设置.
        let mut button_row = div()
            .flex()
            .flex_row()
            .gap(px(16.))
            .items_center()
            // 修复「按钮需要双击」: 根容器挂了 WindowControlArea::Drag (整窗 HTCAPTION),
            // 而 Windows hit-test 回调 (gpui-pre window.rs on_hit_test_window_control)
            // 只要 mouse_hit_test.ids 命中任一 Drag hitbox 就返回 HTCAPTION ——
            // 按钮自身 hitbox 是 Normal 行为不阻断遍历, MouseDown 一路冒泡到根容器
            // → OS 进入标题栏拖动/激活流程吞掉 click (首击仅激活窗口, 故需双击).
            // occlude() = HitboxBehavior::BlockMouse: hit_test 遍历到此处即 break,
            // 根容器的 Drag hitbox 不再进入 ids → 按钮区域走 HTCLIENT 正常单击路径.
            .occlude()
            .child(
                Button::new("reset")
                    .ghost()
                    .icon(IconName::RefreshCw)
                    .tooltip("重置")
                    .with_size(px(56.))
                    .rounded(px(9999.))
                    .on_click(on_reset_click),
            )
            .child(
                Button::new("start-pause")
                    .ghost()
                    .icon(if running {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .tooltip(if running { "暂停" } else { "开始" })
                    .with_size(px(56.))
                    .rounded(px(9999.))
                    .on_click(on_toggle_click),
            );
        // F18: 快进已移入悬停顶栏 (对齐旧版 Navbar v-if isTimerRunning && devMode,
        // 两种模式均可用); 完整模式按钮行回归旧版 Buttons.vue: 重置/开始(暂停)/设置.
        button_row = button_row.child(
            // S8: 「设置」按钮 —— 点击切换设置面板展开/收起.
            Button::new("settings")
                .ghost()
                .icon(IconName::Settings)
                .tooltip("设置")
                .with_size(px(56.))
                .rounded(px(9999.))
                .on_click(on_settings_click),
        );

        // 主区: 计时内容占满全宽 (状态文字 / 环形进度 / 按钮, 垂直居中),
        // 对齐旧版 drawer-content 布局; 设置面板以覆盖抽屉形式叠在右侧.
        let main_area = div()
            .flex_1()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(24.))
            // S2: 状态文字, 「就绪」大字置于环形上方 (F5: 随 TimerStatus 动态展示).
            // (旧版: text-3xl font-medium, 前景色 80% 不透明度).
            .child(
                div()
                    .text_3xl()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground.opacity(0.8))
                    .child(status_label),
            )
            // S3/S4: 双层环形进度 + 中心倒计时 (F4: 接入真实进度).
            // 外圈细环 = 循环总进度 (accent); 内圈粗环 = 当前阶段进度 (primary);
            // 暂停时 phase_progress 按 previous_status 计算分母 (§5, TimerState 内部处理);
            // 尺寸按窗口封顶 372x560 贴合计算 (外环 316px, 左右边距 ~28px;
            // 倒计时 72px), 收紧旧版四周留白过多的观感.
            .child(
                RadialProgress::new(cycle_progress)
                    .size(px(316.))
                    .thickness(px(5.))
                    .color(theme.accent)
                    .child(
                        RadialProgress::new(phase_progress)
                            .size(px(288.))
                            .thickness(px(16.))
                            .color(theme.primary)
                            // 完整模式: 环心尺寸 72/26px, gap 4px, 默认 phi 行高.
                            .child(center_countdown(
                                theme,
                                &time_text,
                                &cycle_text,
                                px(72.),
                                px(26.),
                                px(4.),
                                false,
                            )),
                    ),
            )
            // S5: 按钮行 —— ghost 圆形图标按钮 + tooltip「重置/开始(暂停)/设置」.
            // 旧版 w-18/h-18(=72px); 窗口缩小后下调至 56px;
            // F3: 中间按钮随运行态切换 Play/Pause 图标与 tooltip (对齐旧版 v-if isTimerRunning).
            .child(button_row);

        // F11/P2: 窗口拖拽 —— 仅用 Windows Drag hitbox (WM_NCHITTEST→HTCAPTION).
        // ⚠️ X11/Wayland 的 start_window_move() 会 ungrab_pointer + _NET_WM_MOVERESIZE,
        //   吞掉后续 mouseup → 按钮/滑块 click/drag 全部失效 (即使加 default_prevented()
        //   守卫也无法覆盖 Slider/Switch —— 它们不调 prevent_default).
        //   X11 后端 on_hit_test_window_control 是空实现 (x11/window.rs:1770),
        //   Drag area 在 Linux/WSLg 下无效 —— 开发环境用 WM 自带方式移动 (Alt+drag).
        //   目标平台 Windows 的 Drag hitbox 路径完整可用.

        // F9/P2: 根容器按模式分支 —— 精简模式仅剩居中倒计时 (+悬停顶栏, 旧版
        // Countdown 独立居中 pb-3); 完整模式 = 主区 + (可选) 右侧设置抽屉.
        // 两分支同为 Div 类型, if/else 直接赋值.
        let compact = self.compact;
        let mut root = if compact {
            // F11/P2: 紧凑模式根容器不画背景 —— 窗口 Transparent (main.rs) 透出桌面,
            // 对齐旧版 compact 时 backgroundColor:transparent 的「桌面小组件」观感;
            // 完整模式仍画主题色, 视觉不变.
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.foreground)
                // 紧凑模式: 76/16px, gap 2px + 紧行高 (line_height=字号等高).
                // - 字号 52→76: "00:00" 等宽约占 228px/280px, 收紧两侧留白;
                // - 紧行高消除 phi()≈1.618 默认行高的多余垂直留白 (中间空白主因);
                // - 内容块 ~94px < 窗口高度 135px, flex 居中不被裁剪.
                .child(center_countdown(
                    theme,
                    &time_text,
                    &cycle_text,
                    px(76.),
                    px(16.),
                    px(2.),
                    true,
                ))
                // F11/P2: 拖拽区域 —— 非交互区按住即拖动窗口 (对齐旧版 App.vue
                // startDragging). Windows 后端将 WindowControlArea::Drag hitbox 映射为
                // HTCAPTION (gpui-pre-windows events.rs:991), 由 OS 原生处理拖动;
                // 按钮/滑块等交互元素自带 hitbox, 天然排除拖拽 (§5 拖拽排除).
                .window_control_area(gpui_kit::WindowControlArea::Drag)
        } else {
            div()
                .relative()
                .size_full()
                .flex()
                .flex_row()
                .bg(theme.background)
                .text_color(theme.foreground)
                // F11/P2: 完整模式同样支持非交互区拖拽 (见紧凑分支注释).
                .window_control_area(gpui_kit::WindowControlArea::Drag)
                .child(main_area)
        };

        // S8: 设置面板仅在完整模式且 settings_open 时渲染 (精简模式无设置入口, 对齐旧版);
        // 右侧覆盖抽屉 (S6 滑块 / S7 主题下拉 / S8 开关与底部). 旧版宽度 w-80 = 320px,
        // 窗口缩小后下调至 240px.
        if !compact && settings_open {
            // 点击侧边栏外区域收起 (设计指南: sheet 应可关闭): 全窗口透明遮罩,
            // occlude() → HitboxBehavior::BlockMouse (div.rs:1296), 阻断底层按钮的
            // click/hover 穿透; 插入在面板之前 → 面板 hitbox 在前层仍可交互,
            // 悬停顶栏后挂载亦不受影响.
            let on_scrim_click = cx.listener(
                |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    this.settings_open = false;
                    cx.notify();
                },
            );
            root = root.child(
                div()
                    .id("settings-scrim")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .occlude()
                    .on_click(on_scrim_click),
            );
            // 面板底部「关闭」按钮 —— 避开顶部悬停顶栏的「关闭应用」按钮
            // (顶栏占顶部 64px 且在最前层, 头部右侧 ✕ 会与其重叠误触).
            let on_settings_close = cx.listener(
                |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    this.settings_open = false;
                    cx.notify();
                },
            );
            root = root.child(settings_panel(
                theme,
                theme_name,
                theme_select,
                switch_row("autostart", "自动启动", autostart, on_autostart_change),
                switch_row("sound", "提示音", sound, on_sound_change),
                // S8/F6: 恢复默认按钮 —— ghost 全宽文本按钮 (对齐旧版 btn-ghost w-full).
                Button::new("restore-default")
                    .ghost()
                    .label("恢复默认设置")
                    .w_full()
                    .with_size(px(36.))
                    .mt(px(24.))
                    // 领域派生的稳定 ElementId.
                    .on_click(on_restore_click),
                Button::new("settings-close")
                    .ghost()
                    .label("关闭")
                    .w_full()
                    .with_size(px(36.))
                    .mt(px(8.))
                    // 领域派生的稳定 ElementId.
                    .on_click(on_settings_close),
                [
                    SliderSpec {
                        label: "专注时间",
                        value: focus_value,
                        state: &self.focus_minutes,
                    },
                    SliderSpec {
                        label: "休息时间",
                        value: break_value,
                        state: &self.break_minutes,
                    },
                    SliderSpec {
                        label: "循环次数",
                        value: cycles_value,
                        state: &self.total_cycles,
                    },
                ],
            ));
        }

        // F10/P2 + F9: 悬停顶栏 —— 顶部 64px 热区 (对齐旧版 Navbar h-16), 默认透明,
        // 鼠标移入淡入. 左组: 精简模式专属 重置/开始(暂停) + dev&运行中 快进
        // (对齐旧版 v-if); 右组: 切换模式/最小化/关闭 (两种模式均有).
        // on_hover 核实: div.rs:1707 StatefulInteractiveElement::on_hover(&bool, ...);
        // 旧版 transition-opacity 300ms 动画 GPUI 无 CSS transition, 降级为瞬时切换 (§5 差异记录位).
        let navbar_opacity = if self.navbar_hovered { 1.0 } else { 0.0 };
        let on_minimize_click = cx.listener(
            |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                // v1.0.1 bugfix (沿用旧版 Navbar.vue): 最小化前先重置 hover 态,
                // 防止恢复后顶栏残留可见.
                this.navbar_hovered = false;
                window.minimize_window();
                cx.notify();
            },
        );
        let on_close_click = cx.listener(
            |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                // 旧版 close = 退出应用 (无托盘最小化逻辑); 关闭最后窗口 → 应用退出.
                this.navbar_hovered = false;
                window.remove_window();
                let _ = cx;
            },
        );
        // F10: 顶栏 occlude() 阻断根容器 Drag hitbox 穿透到按钮
        // (同 button_row line 725-727 的修复). 顶栏空白区域暂不支持拖拽 ——
        // GPUI WM_NCHITTEST 回调 (window.rs:2533-2540) 无法区分「鼠标在按钮上」
        // 还是「在空白处」: 若加 Drag hitbox, 按钮单击被 OS 标题栏拖动流程吞掉
        // (需双击); 若不加, 空白区域不可拖. 二者互斥, 优先保证按钮单击.
        let hover_strip = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(64.))
            .occlude()
            .id("navbar-hover-strip")
            .on_hover(cx.listener(
                |this: &mut Self, hovered: &bool, _: &mut Window, cx: &mut Context<Self>| {
                    if this.navbar_hovered != *hovered {
                        this.navbar_hovered = *hovered;
                        cx.notify();
                    }
                },
            ))
            .child({
                // 左组: 精简模式专属控制 (旧版 Navbar navbar-start v-if="compact") + dev 快进.
                let mut nav_left = div().flex().flex_row().items_center().gap(px(4.));
                if compact {
                    // 注: listener 句柄非 Copy, 顶栏按钮单独创建实例 (与主按钮行各自持有).
                    let on_nav_reset = cx.listener(
                        |this: &mut Self,
                         _: &ClickEvent,
                         _: &mut Window,
                         cx: &mut Context<Self>| {
                            this.reset(cx);
                        },
                    );
                    let on_nav_toggle = cx.listener(
                        |this: &mut Self,
                         _: &ClickEvent,
                         _: &mut Window,
                         cx: &mut Context<Self>| {
                            this.toggle_start_pause(cx);
                        },
                    );
                    nav_left = nav_left
                        // F3/F9: 重置.
                        .child(
                            Button::new("nav-reset")
                                .ghost()
                                .icon(IconName::RefreshCw)
                                .tooltip("重置")
                                .with_size(px(36.))
                                .rounded(px(9999.))
                                .on_click(on_nav_reset),
                        )
                        // F3/F9: 开始/暂停.
                        .child(
                            Button::new("nav-start-pause")
                                .ghost()
                                .icon(if running {
                                    IconName::Pause
                                } else {
                                    IconName::Play
                                })
                                .tooltip(if running { "暂停" } else { "开始" })
                                .with_size(px(36.))
                                .rounded(px(9999.))
                                .on_click(on_nav_toggle),
                        );
                }
                if cfg!(feature = "dev") && running {
                    // F18: 快进 —— 仅 dev feature 构建且运行中
                    // (对齐旧版 import.meta.env.DEV 门控; cargo build --features dev).
                    let on_nav_ff = cx.listener(
                        |this: &mut Self,
                         _: &ClickEvent,
                         _: &mut Window,
                         cx: &mut Context<Self>| {
                            this.timer.fast_forward();
                            cx.notify();
                        },
                    );
                    nav_left = nav_left.child(
                        Button::new("nav-fast-forward")
                            .ghost()
                            .icon(IconName::FastForward)
                            .tooltip("快进")
                            .with_size(px(36.))
                            .rounded(px(9999.))
                            .on_click(on_nav_ff),
                    );
                }

                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .px(px(12.))
                    .pt(px(8.))
                    .opacity(navbar_opacity)
                    .child(nav_left)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.))
                            // F9: 切换模式 —— 精简/完整互切.
                            .child(
                                Button::new("toggle-mode")
                                    .ghost()
                                    .icon(IconName::Contrast)
                                    .tooltip("切换模式")
                                    .with_size(px(36.))
                                    .rounded(px(9999.))
                                    .on_click(on_mode_toggle_click),
                            )
                            // F3/F10: 最小化 —— ghost 圆形图标按钮 + tooltip (对齐旧版).
                            .child(
                                Button::new("minimize")
                                    .ghost()
                                    .icon(IconName::Minus)
                                    .tooltip("最小化")
                                    .with_size(px(36.))
                                    .rounded(px(9999.))
                                    .on_click(on_minimize_click),
                            )
                            // F10: 关闭 —— 用 Close (lucide X 形, 在默认图标集内);
                            // IconName::X 枚举存在但 SVG 未嵌入默认集, 会渲染空白.
                            .child(
                                Button::new("close-window")
                                    .ghost()
                                    .icon(IconName::Close)
                                    .tooltip("关闭")
                                    .with_size(px(36.))
                                    .rounded(px(9999.))
                                    .on_click(on_close_click),
                            ),
                    )
            });
        root = root.child(hover_strip);
        root
    }
}

/// S4: 环心倒计时 —— 大号等宽加粗 MM:SS (primary) + 下方 x/y 循环计数 (accent).
/// 对齐旧版 `Countdown.vue` (text-8xl font-bold mono / text-4xl accent); 文本随 TimerState 动态.
/// F9: 字号参数化 —— 紧凑模式窗口内容区仅 ~100px 高, 沿用完整模式尺寸 (72+26≈121px)
/// 会溢出容器; flex 居中在溢出时向上裁剪, 视觉上偏上 —— 紧凑模式改用更小字号保证真正居中.
fn center_countdown(
    theme: &Theme,
    time_text: &str,
    cycle_text: &str,
    time_size: Pixels,
    cycle_size: Pixels,
    gap: Pixels,
    tight_leading: bool,
) -> impl IntoElement {
    // GPUI 默认行高 = phi() ≈ 1.618 (style.rs:494): 64px 字号的行盒高达 ~103px,
    // 字形只占其中一部分 —— 上下多余的 leading 是紧凑模式「中间空白大」的主因.
    // tight_leading=true 时行高压到与字号等高 (line_height, styled.rs:740),
    // 消除多余垂直留白; 完整模式保持默认 phi 行高不变.
    // MM:SS 等宽加粗 (完整模式 72px; 原 text-8xl=96px, 窗口缩小后等比下调).
    let mut time_el = div()
        .text_size(time_size)
        .font_weight(FontWeight::BOLD)
        .font_family(theme.mono_font_family.clone())
        .text_color(theme.primary)
        .child(time_text.to_string());
    // x/y 循环计数 (完整模式 26px).
    let mut cycle_el = div()
        .text_size(cycle_size)
        .font_family(theme.mono_font_family.clone())
        .text_color(theme.accent)
        .child(cycle_text.to_string());
    if tight_leading {
        time_el = time_el.line_height(px(time_size.as_f32()));
        cycle_el = cycle_el.line_height(px(cycle_size.as_f32()));
    }
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(gap)
        .child(time_el)
        .child(cycle_el)
}

/// S6: 单个滑块行的展示参数 (label + 当前值) 与状态句柄.
struct SliderSpec<'a> {
    label: &'static str,
    value: u32,
    state: &'a Entity<SliderState>,
}

/// S6: 设置面板 —— 「设置」标题 + 3× Slider (label + 当前值展示),
/// S7: 主题行 label「主题」+ Select (静态选中 light/dark).
/// S8: 自启动/提示音 Switch 行 + 恢复默认按钮 (受控 toggle, 回调经 cx.listener 写回视图).
/// 布局对齐旧版 Settings.vue 抽屉 (bg-base-200, 宽度见调用方).
// 设置面板为纯装配函数, 各行元素由调用方预组装后传入 (SliderSpec 同模式);
// 参数多但均为领域语义明确的行元素, 不再拆分结构体.
#[allow(clippy::too_many_arguments)]
fn settings_panel(
    theme: &Theme,
    theme_name: &str,
    theme_select: &Entity<SelectState<Vec<SharedString>>>,
    autostart_row: impl IntoElement,
    sound_row: impl IntoElement,
    restore_button: impl IntoElement,
    close_button: impl IntoElement,
    rows: [SliderSpec<'_>; 3],
) -> impl IntoElement {
    // 先取出各行 (不借用 cx), 再流式组装.
    let focus_row = slider_row(rows[0].label, rows[0].value, rows[0].state);
    let break_row = slider_row(rows[1].label, rows[1].value, rows[1].state);
    let cycles_row = slider_row(rows[2].label, rows[2].value, rows[2].state);
    // S7/P3: 主题行 —— label「主题」+ Select, 选中 theme_name.
    // theme_select 由调用方传入 (视图持有 Entity).
    let theme_row = theme_select_row(theme_name, theme_select);

    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(240.))
        .border_l(px(1.))
        .border_color(theme.border)
        // 旧版抽屉底色 bg-base-200, 这里用背景色 92% 不透明度近似.
        .bg(theme.background.opacity(0.92))
        .flex()
        .flex_col()
        .items_stretch()
        .p(px(16.))
        // 修复「侧边栏空白处点击收起」: 面板自身 occlude() → BlockMouse hitbox,
        // hit_test (window.rs:1189, rev 遍历) 在面板 hitbox 即 break —— 根容器 Drag
        // hitbox 与 scrim 遮罩均不入 ids; 面板空白区点击不再冒泡到 scrim on_click.
        // 交互控件 (Slider/Switch/Select/Button) 自带 hitbox 先于面板入列, 不受影响.
        .occlude()
        // 标题行: 「设置」+ 版本号 (S8 再补全).
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .mb(px(16.))
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.primary)
                        .child("设置"),
                )
                // 右侧: 版本号. ⚠️ 关闭按钮不放头部 —— 顶栏热区占顶部 64px 且
                // 后挂载在最前层, 头部右侧 ✕ 会与顶栏「关闭应用」按钮重叠误触.
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.foreground.opacity(0.5))
                        .child("v2.0.0"),
                ),
        )
        // 专注时间: 5–60, step 5, 默认 25.
        .child(focus_row)
        // 休息时间: 5–25, step 5, 默认 5.
        .child(break_row)
        // 循环次数: 1–10, 默认 4.
        .child(cycles_row)
        // S7: 主题下拉行 (label「主题」+ Select).
        .child(theme_row)
        // S8: 自启动 / 提示音 开关行 + 恢复默认按钮.
        .child(autostart_row)
        .child(sound_row)
        .child(restore_button)
        // 关闭抽屉按钮置底部 —— 避开顶部悬停顶栏 (64px) 的「关闭应用」按钮,
        // 两者同处右上角会视觉/点击双重冲突 (顶栏后挂载在最前层).
        .child(close_button)
}

/// S6: 单个滑块行 —— label + 当前值 (右对齐加粗), 下方 Slider
/// (Slider 轨道/拇指颜色由组件内部从当前主题读取, 无需外部传入).
fn slider_row(label: &'static str, value: u32, state: &Entity<SliderState>) -> impl IntoElement {
    div()
        .mb(px(16.))
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .mb(px(4.))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
                .child(
                    // 当前值展示: 拖动时 SliderState notify, 视图重渲染即时刷新.
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{value}")),
                ),
        )
        // occlude(): Slider 轨道铺满整行, 阻断行空白区点击穿透到 scrim.
        // (Slider 组件无 InteractiveElement, 用 div 包裹.)
        // 领域派生的稳定 ElementId (coding guides: 禁止列表下标做 id).
        .child(
            div()
                .occlude()
                .child(Slider::new(state).accessibility_label(label.to_string())),
        )
}

/// S7/P3: 主题行 —— label「主题」+ Select (选中 theme_name).
/// 领域派生的稳定 ElementId (coding guides: 禁止列表下标做 id).
/// theme_select 由调用方传入 (视图持有 Entity, 此处只读取引用).
fn theme_select_row(
    theme_name: &str,
    theme_select: &Entity<SelectState<Vec<SharedString>>>,
) -> impl IntoElement {
    div()
        .mb(px(16.))
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .mb(px(4.))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("主题"),
                )
                .child(
                    // 当前选中值展示: 确认时 SelectState notify, 视图重渲染即时刷新.
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(theme_name.to_string()),
                ),
        )
        // S7/P3: 主题 Select —— 确认时经 apply_named_theme 切换命名主题.
        // occlude(): 阻断行空白区点击穿透到 scrim (同 switch_row/slider_row).
        // (Select 组件无 InteractiveElement::occlude, 用 div 包裹.)
        // 领域派生的稳定 ElementId (coding guides: 禁止列表下标做 id).
        .child(
            div()
                .occlude()
                .child(Select::new(theme_select).accessibility_label("主题")),
        )
}

/// S8: 开关行 —— label 在上, 受控 Switch 在下 (对齐旧版 Settings.vue 的 toggle 布局).
/// Switch 为受控组件: checked 由视图传入, on_change 回传请求值, 视图写回字段并 notify
/// (coding guides "State ownership": 受控 toggle, 回调只报告意图).
fn switch_row(
    id: &'static str,
    label: &'static str,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .mb(px(16.))
        // occlude() BlockMouse hitbox 使行内空白区点击不再穿透到 scrim/根容器 Drag.
        .occlude()
        .child(
            div()
                .mb(px(4.))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label)),
        )
        // 领域派生的稳定 ElementId (coding guides: 禁止列表下标做 id).
        // 修复「点击 switch 右侧同行空白区误触 toggle」:
        // gpui-component Switch (switch.rs) 外层是块级 div, 内层 BaseSwitch
        // (gpui-base switch.rs render) 为 h_flex —— 块级子元素默认撑满父宽,
        // on_click 因此覆盖整行. 用 flex-row 包裹使主轴尺寸收缩为内容宽度
        // (仅轨道 ~36px), 空白区落在无交互的包裹层上, 由外层 occlude() 兜底.
        .child(
            div().flex().child(
                Switch::new(id)
                    .checked(checked)
                    .on_change(on_change)
                    .accessibility_label(label),
            ),
        )
}

#[cfg(test)]
mod tests {
    use super::{find_theme_index, legacy_theme_alias};
    use gpui_kit::SharedString;

    /// P3/F8: 旧版主题名迁移映射 —— 仅 light/dark 有对应默认主题.
    #[test]
    fn legacy_alias_maps_light_and_dark() {
        assert_eq!(legacy_theme_alias("light"), Some("Default Light"));
        assert_eq!(legacy_theme_alias("dark"), Some("Default Dark"));
        // 其余旧 DaisyUI 主题名 (cupcake/synthwave…) 无映射 → 回退默认.
        assert_eq!(legacy_theme_alias("cupcake"), None);
        assert_eq!(legacy_theme_alias(""), None);
    }

    /// P3/F8: 选项列表定位 —— 精确匹配优先, 旧名走别名, 未找到返回 None.
    #[test]
    fn find_theme_index_exact_then_alias() {
        let names = vec![
            SharedString::from("Default Light"),
            SharedString::from("Default Dark"),
        ];
        assert_eq!(find_theme_index(&names, "Default Dark"), Some(1));
        // 旧配置值经别名命中.
        assert_eq!(find_theme_index(&names, "light"), Some(0));
        assert_eq!(find_theme_index(&names, "dark"), Some(1));
        // 未知主题名 → None (调用方回退首项).
        assert_eq!(find_theme_index(&names, "cupcake"), None);
    }
}
