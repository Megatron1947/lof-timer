# lof-timer 开发指导（gpui-kit 分支）

> 本文件是 `gpui-kit` 分支的开发指导，面向人类与 AI 协作者。
>
> **分支目标**：用 Rust + [gpui-kit](https://gpui-kit.com/)（GPUI 桌面 UI 框架）**重写整个前端**，
> 移除 Vue / TypeScript / Vite / Tailwind / DaisyUI / Pinia 以及 Tauri WebView 技术栈，
> 产出一个纯原生、无 JS 的 Windows 番茄时钟应用。
> **旧实现保留在 `main` 分支**（本文 §2 的文件引用均指 main 分支代码），作为功能基线参考，不得直接修改 main。

---

## 1. 项目概述

lof-timer 是一个番茄时钟小工具：专注/休息循环倒计时、双层环形进度展示、多主题切换、
精简模式（小窗口常驻）、开机自启、系统托盘、提示音与完成通知。当前仅发布 Windows 版本。

**旧技术栈（main）**：Vue 3 + TS + Vite + Tailwind CSS + DaisyUI（35 个内置主题）+ Pinia；Rust + Tauri 2.x
（无边框透明窗口、托盘、系统通知、store 持久化、autostart、single-instance）。

**新技术栈（本分支）**：
- UI 层只依赖 `gpui-kit` crate（`use gpui_kit::*;`，组件在 `gpui_kit::component`），纯 Rust。
- 系统能力（通知/自启/托盘/音频）通过**窄适配器模块**接入对应 Rust crate，平台差异收敛在适配层内
  （见 §4、§7）。

---

## 2. 旧代码功能点清单（基线）

> 下表「旧实现位置」均在 **main 分支**——本分支已删除旧栈文件，仅供参照：`git show main:<path>` 或 IDE 切分支查看。
> 新版本无需 1:1 复刻 UI/交互，但**行为语义必须保留**。

| # | 功能 | 旧实现位置 | 说明 |
|---|------|-----------|------|
| F1 | 计时状态机：就绪→专注中⇄休息中→结束，暂停/恢复 | `src/stores/timerStore.ts`、`src/composables/useTimerLogic.ts` | 暂停时记录 `previousStatus`，恢复回原阶段；从「结束」再开始 = 全量重置 |
| F2 | 1 秒倒计时 tick + 阶段自动切换 | `timerStore.startTimer`（`setInterval(…, 1000)`）+ `useTimerLogic.countdownHandler/switchStatus` | 休息结束后 `currentCycle++`，达上限→结束 |
| F3 | 开始 / 暂停 / 重置按钮 + tooltip | `src/components/Buttons.vue`（完整模式）、`Navbar.vue`（精简模式） | 圆形 ghost 按钮 + 图标 |
| F4 | 双层环形进度条：内圈粗=当前阶段进度，外圈细=循环总进度；中心显示 MM:SS 与 x/y | `src/App.vue`（progress/cycleProgress computed）、`RadialProgress.vue`、`Countdown.vue` | DaisyUI `.radial-progress` CSS 变量实现 |
| F5 | 状态文字展示（就绪/专注中/休息中/暂停/结束） | `App.vue` + `src/types/timer.ts`（枚举值即中文文案） | — |
| F6 | 设置面板：专注时间(5–60, step5) / 休息时间(5–25, step5) / 循环次数(1–10) 滑块；主题下拉；自启动开关；提示音开关；恢复默认；版本号 v1.0.x | `src/components/Settings.vue` | 右侧 drawer 抽屉，宽 80 (w-80=320px) |
| F7 | 配置持久化：加载/保存、正整数校验与默认值兜底、滑块改动 500ms 防抖落盘 | `src/services/configService.ts`（Tauri store，Windows 路径 `%APPDATA%\cn.m19.lof-timer\settings.json`，key=`config`）、`Settings.vue`（useDebounceFn） | 默认值：25 / 5 / 4、theme=light、compact=false、sound=true；自启动状态以系统为准读回 |
| F8 | 多主题切换（35 个 DaisyUI 内置主题，动态列表生成，`data-theme` 挂 `#app`） | `style.css`（daisyui themes: all）、`Settings.vue` | 默认 light；主题名即小写英文 |
| F9 | 精简模式：切换后窗口 280×135 + 置顶 + 隐藏任务栏（正常 380×680），界面仅剩倒计时与悬停顶栏，设置持久化 | `App.vue`（watch(compact)）、`Navbar.vue` | — |
| F10 | 顶部导航栏默认隐藏、鼠标移入淡入；含：重置/开始暂停(精简模式)、快进(dev)、切换模式、最小化、关闭 | `src/components/Navbar.vue` | v1.0.1 修复：窗口最小化→恢复后 hover 态不得残留 |
| F11 | 无边框 + 透明背景窗口；点击非交互区域可拖动；启动时隐藏→显示并居中（防闪烁） | `tauri.conf.json`、`App.vue onMounted` | 拖拽需排除 button/input/select/label |
| F12 | 动态窗口标题：暂停 / 「专注中 MM:SS」/「休息中 MM:SS」/ lof-timer | `App.vue windowTitle` + watch → `setTitle` | — |
| F13 | 系统托盘：图标 tooltip "lof-timer"、菜单[退出]、左键双击→还原+显示+聚焦 | `src-tauri/src/lib.rs`（TrayIconBuilder） | — |
| F14 | 单例模式：二次启动时聚焦已有主窗口 | `lib.rs`（tauri-plugin-single-instance） | — |
| F15 | 开机自启开关（enable/disable/isEnabled） | `configService.ts setAutoStart/updateAutoStart` | Windows Run 注册表 |
| F16 | 系统通知 + 权限请求：阶段切换/全部完成时弹通知，文案见 §5 | `src/services/notificationService.ts`、`useTimerLogic.ts` | — |
| F17 | 提示音：focusEnd / breakEnd / totalCyclesEnd 三种音效，受「提示音」设置门控 | `src/services/audioService.ts`（HTMLAudioElement） | ⚠️ **旧仓库 `public/audio/` 无任何 mp3（仅 README）**，当前发布版实际无声——新分支必须补齐三种音效（选音标准见 `assets/audio/README.md`）并验证播放 |
| F18 | 快进按钮：仅开发模式显示，将剩余时间置为 1s 以便快速测试阶段切换 | `Navbar.vue`（`import.meta.env.DEV`）+ `store.fastForward` | Rust 侧用 debug build 门控 |
| F19 | 配置加载完成前显示骨架屏 | `App.vue v-if="!initialized"` + DaisyUI skeleton | — |

---

## 3. 迁移 TODO（优先级 P0→P4，难度 E=易 M=中 H=难）

> 勾选规则：完成并自测通过后打 `[x]`。同一任务内「需核实」项见 §7。

### P0 · 核心计时闭环（MVP，可独立运行）

- [x] **P0/M** 界面骨架（静态先行，逐个子任务提交验证）：先不考虑组件间互动，一个个摆上界面；
      全部确认符合预期后，再逐项接入状态与事件实现动态（F3/F4/F6 的外壳先行）。子任务顺序：
  - [x] **S1/E** 整体布局容器：垂直居中三区块（状态文字区 / 环形进度区 / 按钮区）+ 设置面板占位，用占位文案验证布局；窗口尺寸沿用旧版 380×680（`WindowBounds::centered`），设置面板为右侧覆盖抽屉
  - [x] **S2/E** 状态文字：「就绪」大字，置于环形上方
  - [x] **S3/M** 双层环形进度条（静态值）：自定义 Element + paint 画两环 —— 内圈粗=当前阶段进度(75%)、外圈细=循环总进度(25%)；中心留空可嵌套。实现为 `radial_progress.rs` 的 `RadialProgress`(单环+中心slot, 两层组合), 绘制复用 gpui-base `Arc/ArcData`+canvas
  - [x] **S4/E** 中心倒计时文本：大号等宽加粗 `MM:SS` + 下方 `x/y`，绝对定位居中环心（F4）
  - [x] **S5/E** 按钮行：重置 / 开始(暂停) / 设置 —— ghost 圆形图标按钮 + tooltip「重置/开始/设置」，点击暂只 println（F3）。`Button::ghost().icon(IconName).with_size(px72).rounded(px9999)` + `on_click`
  - [x] **S6/M** 设置面板 · 滑块：3× Slider（专注 5–60 step5 默认25 / 休息 5–25 step5 默认5 / 循环 1–10 默认4），label + 当前值展示（F6）。视图持有 `Entity<SliderState>`，`Slider::new(&state)`；拖动即时刷新当前值（落盘属「配置持久化」任务）
  - [x] **S7/M** 设置面板 · 主题下拉：Select 列 gpui-kit 自带主题（light/dark 起），静态选中（F8）。`SelectState::new(vec!["light", "dark"], Some(IndexPath::new(0)), window, cx)` 经 `cx.new` 创建（window 由外层捕获）；`cx.subscribe` 订阅 `SelectEvent::Confirm` → `Theme::change` 切换主题。落盘留待后续任务
  - [x] **S8/E** 设置面板 · 开关与底部：2× Switch（自启动/提示音）+ 恢复默认按钮 + 版本号 v1.0.x（F6/F7）。`Switch::new(id).checked(bool).on_change(Fn)`（受控组件，无 SwitchState），回调经 `cx.listener` 写回视图字段 + `cx.notify()`；面板默认收起，点「设置」按钮切换展开/收起；恢复默认按钮点击暂只 println。落盘留待「配置持久化」任务
- [x] **P0/E** 计时状态机 + start/pause/resume/reset —— `src/timer.rs` 纯逻辑模块 (11 单测); tick 用 `cx.spawn` + `background_executor().timer(1s)` 循环, Task 句柄存视图 drop 即取消 —— `TimerStatus` 枚举、阶段切换、
      `previousStatus` 快照恢复逻辑（F1）。tick 用 GPUI 异步任务实现（读 coding guides
      "Async work and side effects" 选 `cx.spawn`/定时唤醒的正确姿势，**不要照搬 setInterval 语义**）
- [x] **P0/E** 状态文字 + MM:SS 倒计时文本 + x/y 循环计数显示（F3/F5）—— 随 TimerState 动态刷新, 开始/暂停按钮切换 Play/Pause 图标
- [x] **P0/M** 双层环形进度条自定义元素：内圈粗(当前阶段)+外圈细(总循环)，中心嵌套内容。
      已按 coding guides "Custom elements" 实现 (`radial_progress.rs`, 复用 gpui-base Arc/ArcData+canvas);
      接入真实进度, 暂停时按 `previousStatus` 计算分母（§5）（F4）
- [x] **P0/E** 配置持久化 —— `src/config.rs` (8 单测): toml + serde, 宽松提取校验纯函数
      (`from_toml_value`/`from_legacy_json`, 非正整数回退默认), 「临时文件+rename」原子写,
      一次性迁移旧 settings.json 已实现; AppView::new 启动加载并初始化滑块/主题/开关/计时器.
      ⚠️ 路径差异说明: Windows 下直接拼 `%APPDATA%\cn.m19.lof-timer` (directories crate 的
      ProjectDirs 会多一层 `<org>\<app>\config`, 与旧版路径不符), 非 Windows 平台用 directories
- [x] **P0/M** 设置面板联动 —— AppView 持有 `AppConfig` 作为落盘单一来源:
      滑块订阅 `SliderEvent::Change` → `TimerState::apply_config`(§5 clamp/立即 FINISHED, 4 新单测)
      + ~500ms 防抖落盘(drop 旧 Task 重开); 开关/主题/恢复默认立即落盘;
      恢复默认对齐旧版 resetConfig(滑块 set_value 回默认 + apply_config clamp, 不清空运行时状态)（F6）

### P1 · 提醒与系统集成

- [x] **P1/E** 应用内通知兜底 —— tick 任务侧无 &mut Window, 经 `AppContext::update_window`
      (存 `window_handle`) 借出窗口后调 `WindowExt::push_notification`; 文案逐字沿用 §5,
      失败静默降级仅日志 (对齐旧版 catch)
- [ ] **P1/H** Windows 系统级 Toast 通知：调研外部 crate / `windows` API；注意旧实现有权限请求流程，
      原生方案语义不同，允许降级为「应用内通知 + 提示音」并在 UI 上说明（F16）
- [x] **P1/E~M** 开机自启 —— ✅ `src/win32.rs` `win32::autostart`：HKCU Run 注册表读写
      （`windows` crate Win32_System_Registry，无额外依赖），run key 沿用旧值；启动时以系统
      实际状态为准读回（配置值仅兜底），恢复默认设置同步取消注册表自启（F15）

### P2 · 窗口与外壳行为

- [x] **P2/M~H** 无边框窗口 + 拖拽区域 —— ✅ Windows 默认即无边框（gpui-pre-windows Normal kind
      仅 `WS_SYSMENU` 无 `WS_CAPTION`，window.rs:504-517）+ `is_resizable:false`；拖拽用根容器
      `.window_control_area(WindowControlArea::Drag)` → hit test 映射 HTCAPTION（events.rs:991），
      OS 原生处理拖动；交互元素自带 hitbox 天然排除（F11）。
      ⚠️ **平台差异**：X11 后端 `on_hit_test_window_control` 是空实现
      （gpui-pre-linux x11/window.rs:1770），Drag area 在 Linux/WSLg 下无效；
      `Window::start_window_move()` 在 X11/Wayland 有效但会 ungrab_pointer +
      _NET_WM_MOVERESIZE，吞掉后续 mouseup → 按钮/滑块 click/drag 全部失效
      （即使加 default_prevented() 守卫也无法覆盖 Slider/Switch —— 它们不调
      prevent_default）。故仅保留 Windows Drag hitbox 路径；Linux/WSLg 开发环境
      用 WM 自带方式移动窗口（Alt+drag / Super+drag）。
      ⏳ Windows 实机拖拽待回归
- [x] **P2/H** 透明背景窗口 —— ✅ `window_background: WindowBackgroundAppearance::Transparent`
      （Windows DWM composition attribute / X11 update_transparency，§7）；仅紧凑模式根容器不画
      `.bg()` 透出桌面，完整模式保持主题色（对齐旧版行为）（F11/F8）
- [x] **P2/M~H** 精简模式：运行时切换窗口尺寸 380×680 ⇄ 280×135 + 置顶 + 隐藏任务栏；
      精简界面 = 仅倒计时 + 悬停顶栏（重置/开始暂停/快进(dev)）（F9）。平台 API 需核实（§7）
      —— ✅ 尺寸切换(`Window::resize`)+紧凑 UI+持久化+启动即紧凑修正 已落地；置顶/隐藏任务栏
      经 `src/win32.rs` HWND 路线实现（WS_EX_TOOLWINDOW + SetWindowPos TOPMOST，随模式切换），
      Windows-only、其他平台静默降级；⏳ 实机效果待 Windows 验证
- [x] **P2/E~M** 悬停顶栏：默认透明、移入淡入，含 模式切换 / 最小化 / 关闭；修复「恢复后 hover 残留」
      —— ✅ 完成：hover 残留修复沿用旧版策略（最小化/关闭前先重置 hover 态，无需窗口激活事件）；
      淡入动画降级为瞬时切换（见 §5 差异说明）（F10）
- [x] **P2/M** 最小化 / 还原 / 关闭窗口动作 —— ✅ `Window::minimize_window()` /
      `Window::remove_window()`（§7 已核实），悬停顶栏按钮接入；close=退出无拦截需求，
      默认行为即可
- [x] **P2/H** 系统托盘 —— ✅ `src/win32.rs` `win32::tray`：Shell_NotifyIconW + 专用隐藏消息窗口
      + 独立线程消息循环（未用 tray-icon crate）；tooltip "lof-timer"、右键菜单[退出]、
      左键双击→SW_RESTORE+SetForegroundWindow（F13）。图标复用 `assets/icons/`。
      ⏳ Windows 实机待回归
- [x] **P2/E~M** 单例模式 —— ✅ `src/win32.rs` `win32::single_instance`：CreateMutexW
      （`Global\lof-timer-single-instance`）+ WM_COPYDATA（magic 'LTMR'）跨进程激活；
      接收端经 SetWindowsHookExW(WH_GETMESSAGE) 在消息泵层拦截（gpui 事件循环无
      WM_COPYDATA 分发），ShowWindow(SW_RESTORE)+SetForegroundWindow；二次启动定位失败时
      静默退出无副作用（F14）
- [x] **P2/E** 动态窗口标题（规则见 §5），API 需核实（§7）—— ✅ `TimerState::window_title` +
      render() 每次同步 `set_window_title`，含单测（F12）

### P3 · 主题与打磨

- [x] **P3/E~M** 主题系统：**直接采用 gpui-kit 自带的成套主题方案** —— ✅ 完成：下拉选项由
      `ThemeRegistry::global(cx).sorted_themes()` 动态生成；切换经 `Theme::update` + `apply_config`
      （一步装填 slot/颜色/字体/radius/mode，edit() 收尾自动 sync_base+refresh_windows）；
      启动应用持久化主题；旧配置 light/dark 经 `legacy_theme_alias` 纯函数迁移（2 新单测），
      未知名回退默认；选择即切换 + 立即落盘保持旧交互（F8）。
      **主题清单**：crates.io crate 仅内嵌 Default Light/Dark；官网文档所述 20+ 主题在 GitHub
      仓库 `themes/` 目录（不随 crate 发布）。已复制上游 21 个 JSON（共 36 套，Apache-2.0，
      commit 38686fc）至 `assets/themes/`（含 LICENSE + README 出处说明），经 `src/themes.rs`
      `include_str!` 编译期嵌入 + 启动时 `load_themes_from_str` 注册（重名跳过；1 新单测校验
      JSON 完整性），下拉动态列出全部 38 项
- [x] **P3/E** 配置加载骨架屏 —— ✅ 完成：配置加载异步化（旧版 Tauri IPC 语义对齐）：
      `cx.spawn` + `background_executor().spawn(config::load)` 后台读盘不阻塞首帧，
      `.detach()` 一次性任务；完成后经 `update_window` 借出窗口调 `finish_init`
      （滑块 set_value / 主题装填 / 开关 / 计时器 apply_config / 紧凑收缩）并置
      `initialized=true`；render() 在 !initialized 时渲染 Skeleton 占位（状态条/圆环/
      三按钮，尺寸对应真实 UI，自带脉冲动画取 theme().skeleton）（F19）
- [x] **P3/E** 快进按钮（提前实现以便验证通知链路）：`cfg!(debug_assertions)` + 运行中才渲染
      (对齐旧版 v-if), `TimerState::fast_forward` 剩余置 1s; P2 悬停顶栏完成后移入顶栏（F18）

### P4 · 收尾与发布

> ✅ **前置步骤已完成**（分支初始清理提交）：删除全部旧栈文件（`src/`、`index.html`、`package.json`、
> pnpm-lock / vite / tsconfig / prettier 配置、`public/`(audio README → `assets/audio/README.md`)、`src-tauri/`
> (icons → `assets/icons/`，含 2048px 源图)、`.run/`、旧 ci.yml)；保留：`assets/`、`screenshots/`、CHANGELOG、LICENSE。

- [x] **P4/M** CI/Release 新建（旧 ci.yml 已随前端移除，历史可见 git）：cargo fmt/clippy(-D warnings) + cargo test +
      Windows 构建；NSIS 安装包或裸 exe（可先裸 exe）；tag `v*` 触发发布沿用旧习惯；
      应用标识沿用 `cn.m19.lof-timer`，保证与旧版本的自启项/数据目录兼容
      —— ✅ `.github/workflows/ci.yml`: push/PR 跑 fmt+clippy(-D warnings)+test (Linux)
      → Windows release 构建上传裸 exe artifact; tag `v*` 追加 NSIS 安装包构建并发布
      GitHub Release (版本取自 tag, /DAPP_VERSION 注入); CI 已验证全绿 (run #19)
- [x] **P4/E** 更新 README（技术栈/目录结构/开发命令，当前仍为旧栈描述）与 CHANGELOG
- [ ] **P4/E** 提示音播放（最低优先级，最后处理）：`rodio` crate 适配器，按设置门控；需补齐 3 个 mp3 资源（F17），
      选音标准见 `assets/audio/README.md`（1–3s、音量适中）；发布前验证文件存在与播放成功/失败路径

---

## 4. 技术映射：旧能力 → 新方案

| 旧能力 | 旧实现 | 新方案 | 难度 | 备注 |
|--------|--------|--------|------|------|
| UI 组件 | Vue + DaisyUI/Tailwind | `gpui_kit::component`（Button/Slider/Select/Switch/Tooltip/Settings…） | — | 见 skill 组件目录；stateful 组件持 `Entity<State>` |
| 状态管理 | Pinia store | GPUI `Entity<T>` + 视图订阅；计时器作为独立 state entity，视图经 `cx.notify` 刷新 | M | 遵守 coding guides "State ownership" |
| 配置存储 | tauri-plugin-store（settings.json, JSON） | `toml` + `directories` crate → `%APPDATA%\cn.m19.lof-timer\config.toml`（少量扁平配置选 TOML：注释自解释、报错带行列；JSON 为备选，SQLite/YAML 不推荐） | E | 字段名沿用旧 schema；首启一次性从旧 JSON 迁移 |
| 通知 | tauri-plugin-notification | 兜底：`window.push_notification`；进阶：OS Toast（外部 crate） | E/H | 先兜底后进阶 |
| 提示音 | HTMLAudioElement + mp3 | `rodio` + assets 目录 | E | **资源缺失，需补齐** |
| 自启动 | tauri-plugin-autostart | winreg/autostart crate（HKCU Run） | E~M | run key 名称沿用旧值 |
| 单例 | tauri-plugin-single-instance | Windows 命名互斥量 (+可选命名管道激活) | E~M | — |
| 托盘 | Tauri TrayIconBuilder | `tray-icon` crate + 独立消息线程 | H | — |
| 窗口控制 | `@tauri-apps/api/window`: setTitle/setSize/setAlwaysOnTop/setSkipTaskbar/minimize/close/startDragging/show/center/focus | GPUI Window / platform 层 API —— **全部需对照真实源码核实**（§7），禁止臆造签名 | — | 逐项落地 |
| 计时 tick | setInterval(1000ms) | GPUI 异步任务定时唤醒 | M | 读 coding guides Async 章节定方案 |

---

## 5. 必须保留的行为细节（回归测试点）

- **阶段切换消息与音效**（文案逐字沿用）：
  - 专注→休息：通知「专注时间结束 / 开始休息 ~」+ `focusEnd` 音
  - 休息→专注：通知「休息时间结束 / 开始专注 ~」+ `breakEnd` 音
  - 全部完成：通知「所有循环完成 / 恭喜完成专注~」+ `totalCyclesEnd` 音
  - 音效仅在「提示音」设置开启时播放；通知失败静默降级（旧实现 catch 后仅打日志）
- **循环计数**：每次休息结束时 `currentCycle++`，再判断是否 ≥ totalCycles → FINISHED；
  UI 显示 `min(current, total)/total`
- **暂停/恢复**：进度环按 `previousStatus`（而非 PAUSED）计算分母；恢复到原阶段继续计时
- **从 FINISHED 开始** = 重置全部运行时状态后进入专注
- **运行中改配置**：调小专注/休息时间 → 剩余时间 clamp 到新上限（不延长）；
  循环次数调到小于已完成数 → 立即 FINISHED 并停止 tick
- **取值范围与默认值**：focus 5–60 step 5（默认25）、break 5–25 step 5（默认5）、cycles 1–10（默认4）；
  theme=light、compact=false、sound=true；加载时对非正整数回退默认值
- **防抖**：滑块类设置 ~500ms 防抖落盘；开关类立即落盘
- **窗口标题规则**：PAUSED→`暂停`；FOCUSING→`专注中 MM:SS`；BREAKING→`休息中 MM:SS`；其他→`lof-timer`
- **hover 顶栏**：最小化→恢复后 hover 态必须重置（v1.0.1 bugfix，勿回归）
- **拖拽排除**：button / input / select / label 上不触发窗口拖动
- **已知差异记录位**：若透明窗口/OS Toast 无法对齐旧行为，在此节追加「差异说明」小节

### 差异说明（新实现与旧行为的已确认偏差）

- **悬停顶栏淡入动画**：旧版 `transition-opacity duration-300`；GPUI 无 CSS transition，
  降级为瞬时切换（视觉差异，交互语义不变）。
- **悬停顶栏背景**：旧版仅紧凑模式有 `bg-base-300/40 backdrop-blur-sm`（半透明+背景模糊），
  完整模式本就无背景；GPUI 无元素级 backdrop-blur API（Background 仅纯色/渐变，
  Mica/Blur 为窗口级），实测 popover 底色方案与主体混色观感差，已回退为无背景版本
  （对齐旧版完整模式行为）。
- **启动即紧凑模式**：旧版 `watch(compact)` 非 immediate，持久化 compact=true 时启动窗口仍为
  正常尺寸（旧版缺口）；新版在 `AppView::new` 中立即收缩修正。
- **设置抽屉关闭方式（有意改进，非回归）**：旧版仅能再点「设置」按钮收起（面板打开时
  按钮被覆盖，实际无法收起）；新版三种方式：① 点击侧边栏外区域（全窗口透明遮罩 +
  `occlude()` BlockMouse 阻断底层穿透，div.rs:1296）② 面板头部 ✕ 关闭按钮
  ③ Escape 键（设计指南 Overlays 要求；main.rs `observe_keystrokes` → `close_settings`）。
- **紧凑模式倒计时字号**：旧版 text-8xl(96px) 在 135px 高窗口内溢出（视觉偏上/裁剪）；
  新版紧凑模式用 52/18px，内容块 (~90px) 小于容器高度，flex 居中真正生效。
- **置顶/隐藏任务栏（Windows-only）**：GPUI 无公开 API，经 `src/win32.rs` 直接操作 HWND
  （精简态加 WS_EX_TOOLWINDOW + 清 WS_EX_APPWINDOW → 隐藏任务栏；SetWindowPos(HWND_TOPMOST)
  → 置顶）。非 Windows 平台静默降级（不置顶、正常显示任务栏），行为差异仅影响开发环境。
  ⏳ WSL2/Linux 无法实机验证，需在真实 Windows 上回归。

---

## 6. 开发规范与资料（写代码前必读）

**gpui-kit skill（项目级，随仓库工具管理，不入库）**：`.pi/skills/gpui-kit/SKILL.md`
（另有 `.pi/skills/gpui-kit-design-guides/`；`.pi/` 已在 .gitignore）
- **Coding Guides（规范性要求，非参考建议）**：该目录下 `references/coding-guides.md`。
  新模块/新功能先读 "Architecture at a glance" + "Rules for coding agents"，再读对应章节。
- **Design Guides**：skill `gpui-kit-design-guides`；未安装时取官方文档站「设计指南」章节（见下）
- **官方文档站**（英文对 AI Agent 更友好，优先查英文版）：<https://gpui-kit.com/docs/> —— 简介 / 开始使用 / 编码指南等教程；
  中文对照：`<https://gpui-kit.com/zh-CN/docs/>`
- **组件文档**：索引 <https://gpui-kit.com/component/>（75+ 组件，含基础/表单/布局与高级三类），单组件页面在其下对应子页；
  中文对照：`<https://gpui-kit.com/zh-CN/component/>` · 任务页索引：`https://gpui-kit.com/llms.txt`
- **官方 Rust 文档库（API 查询）**：`https://docs.rs/gpui-kit` —— API 签名以它 + 本地 crate 源码交叉核对为准，
   skill 示例与 docs.rs 冲突时以 docs.rs（对应版本）为准；最新版本见 https://crates.io/crates/gpui-kit
   （当前最新 **0.13.0**）

**开发环境**：WSL2 + Ubuntu **26.04**，GUI 经 WSLg 在 Windows 宿主直接显示（`cargo run` 即可看到窗口）；发布目标平台仍是 Windows。
- 系统依赖（全新环境需装一次）：

  ```bash
  sudo apt update && sudo apt install -y gcc g++ clang libfontconfig-dev libwayland-dev \
    libwebkit2gtk-4.1-dev libxkbcommon-x11-dev libx11-xcb-dev \
    libssl-dev libzstd-dev libasound2-dev vulkan-validationlayers libvulkan1
  ```

- 启动时的 `libEGL warning` / `MESA-LOADER ... failed to retrieve device information` 是 EGL 探测日志，**无害可忽略**（实际渲染走 Vulkan/WSLg GPU 加速）。

**硬性规则（摘自 skill Non-negotiables）**：
1. **永不臆造 API** —— 先查 docs.rs 官方文档 + 本地 crate 源码确认真实签名，再写代码。
   不得按 React/CSS/旧 GPUI 的类比翻译出"看起来像"的方法（最常见失败模式）
2. UI 只依赖 `gpui-kit`；行为归框架、表现归应用，不要在组件层塞颜色布局、也不要在应用样式里塞交互
3. 重复元素必须用**领域派生的稳定 `ElementId`**，禁止列表下标做 id
4. 公共类型不暴露可变字段（builder + reader 方法）；跨模块数据走构造器/读取器
5. `cx` 专指 GPUI Context，其他上下文按内容命名
6. stateful 组件：视图持有 `Entity<State>`，订阅句柄保存在属主视图中（勿放构造函数局部变量）

**测试策略**：
- 纯逻辑单测：状态机迁移、配置校验/clamp、进度百分比计算（不依赖 UI）
- UI 集成测试：`#[gpui_kit::test]` + `TestAppContext`，渲染真实组件并模拟点击，断言计时流程
  （start→tick→暂停→恢复→阶段切换）。细节见 skill `references/gpui/test.md`

**代码风格**：rustfmt + clippy `-D warnings`（与旧 CI 一致）；中文注释沿用项目习惯。

---

## 7. API 核实清单（实现前必须经 docs.rs 官方文档 + 本地 crate 源码交叉确认，禁止猜测）

> ✅ 2025 已完成一轮源码核实（gpui-kit 0.13.0 默认栈 = gpui-pre → Windows 实现为
> `gpui-pre-windows-0.3.16`，以下结论均出自本地 crate 源码，非猜测）：

- [x] `WindowOptions`：透明 ✓ `window_background: WindowBackgroundAppearance`
      （Opaque/Transparent/Blurred/Mica；Windows 下 Transparent → DWM composition attribute 2，
      gpui-pre-windows window.rs:936）；无边框：`titlebar: Option<TitlebarOptions>`（`appears_transparent`
      隐藏系统标题栏，mac+Win）；`window_decorations`(Server/Client) 是 Linux 语义，Windows 不适用
- [x] 运行时改尺寸 ✓ `Window::resize(Size<Pixels>)`（window.rs:3515 → platform resize）；
      **置顶/隐藏任务栏 ✗ GPUI 无此 API** —— 需走 HWND + Win32：`HasWindowHandle::window_handle()`
      在 Windows 返回真实 HWND（gpui-pre-windows window.rs:607），可配 `windows` crate 调
      SetWindowPos(HWND_TOPMOST) / 任务栏隐藏技巧；开发环境 WSL2/Linux 无法实机验证，需降级记录
- [x] 最小化 ✓ `Window::minimize_window()`（window.rs:7610）；关闭 ✓ `Window::remove_window()`
      （window.rs:2972）；close 拦截：旧版 close=退出无拦截需求，默认行为即可；
      `App::on_window_closed` 仅为关闭后通知
- [x] frameless 拖拽：**仅 Windows Drag hitbox**（X11/Wayland 不可用）——
      · Windows：`Div::window_control_area(WindowControlArea::Drag)` → WM_NCHITTEST 映射 HTCAPTION
        （gpui-pre-windows events.rs:991，需 `is_movable:true` 默认成立），OS 原生拖动；
        交互元素自带 hitbox 天然排除拖拽
      · X11/Wayland：Drag area 无效（x11/window.rs:1770 空实现）；
        `start_window_move()` 虽有效但会 ungrab_pointer + _NET_WM_MOVERESIZE，
        吞掉后续 mouseup → 按钮/滑块 click/drag 全部失效（即使加 default_prevented()
        守卫也无法覆盖 Slider/Switch —— 它们不调 prevent_default）。
        Linux/WSLg 开发环境用 WM 自带方式移动窗口（Alt+drag / Super+drag）
- [x] `set_window_title` ✓ `Window::set_window_title(&str)`（window.rs:3670）—— 已实现：
      render() 每次同步 `timer.window_title()`（F12，含单测）
- [x] 周期 tick ✓ 已落地：`cx.spawn` + `background_executor().timer(1s)` 循环，Task drop 即取消
- [x] gpui-kit 自带主题/模式清单、`Theme::change`/命名主题切换 API —— ✅ 已核实（gpui-component-0.13.0
      源码）：默认注册表仅 "Default Light"/"Default Dark"（theme/default-theme.json，shadcn 风格），
      `ThemeRegistry::global(cx).themes()/sorted_themes()` 枚举、`load_themes_from_str(json)` 可扩展；
      命名主题切换 = `Theme::update(cx, |t| t.apply_config(&config))`（schema.rs:1087，一步装填 +
      切 mode；mod.rs edit() 收尾 sync_base+refresh_windows）——已实现于 app_view.rs `apply_named_theme`
- [x] `ProgressCircle` 双环：未采用 —— 已按 coding guides "Custom elements" 自实现
      `radial_progress.rs`（Arc/ArcData + canvas），嵌套 child 即双层环

---

## 8. 构建 / 发布备注

- 旧 CI（tauri-action，tag `v*`，NSIS 简中）已随前端移除，细节查 git 历史；新版按 §3 P4/M 新建
- 应用标识沿用 **`cn.m19.lof-timer`**（自启 run key、`%APPDATA%` 目录兼容旧版本升级）
- 图标复用 `assets/icons/`（icon.ico / png 系列 + 2048px 源图 app-icon.png）；托盘与安装程序共用
- ⚠️ 音频资源缺失：需新增 `focusEnd.mp3` / `breakEnd.mp3` / `totalCyclesEnd.mp3`
  （选音要求见 `assets/audio/README.md`），放入新 crate assets 并在 CI 中校验存在

---

## 9. 快速参考

```text
分支:      gpui-kit（基于 main@v1.0.x）
开发环境:  WSL2 + Ubuntu 26.04（WSLg，GUI 在 Windows 宿主显示）· 系统依赖见 §6
UI 依赖:   gpui-kit = "0.13.0"（含 GPUI、component、base、assets）
文档站:    https://gpui-kit.com/docs/（英文，优先）· zh-CN 对照
组件索引:  https://gpui-kit.com/component/ · zh-CN 对照
API 查询:  skill + docs.rs 官方文档库 https://docs.rs/gpui-kit（签名以此为准）/ crates.io 查版本
入口形态:  gpui_kit::application().with_assets(...).run(|cx| { gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions…, cx, |w, cx| cx.new(|_| AppView)) })
完整可运行骨架: skill references/recipes.md（tested application recipe）
资源目录:    assets/icons（托盘/安装包图标，含 2048px 源图）· assets/audio/README.md（选音标准）
旧功能基线:  main 分支 `git show main:<path>` / IDE 切分支查看
```
