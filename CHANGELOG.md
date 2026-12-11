# 更新日志

本项目的所有重要变更都将记录在此文件中。

格式基于 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/),
本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [2.0.0] - 2025-07-18

### 新增

- **前端全面重写为纯原生 Rust**：移除 Vue / TypeScript / Vite / Tailwind / DaisyUI / Pinia 与 Tauri WebView，
  改用 [gpui-kit](https://gpui-kit.com/)（GPUI）渲染，单 exe 无 JS、无外部依赖（旧实现保留在 `main` 分支）
- 双层环形进度条自定义元素：内圈粗 = 当前阶段进度，外圈细 = 循环总进度
- 计时状态机纯逻辑模块（`src/timer.rs`），GPUI 异步任务定时 tick，含完整单测
- 配置持久化改为 TOML（`%APPDATA%\cn.m19.lof-timer\config.toml`，原子写），
  首次启动自动迁移旧版 settings.json；滑块改动 ~500ms 防抖落盘
- 主题扩展至 38 套：gpui-kit 默认 Light/Dark + 上游仓库 36 套 DaisyUI 风格主题（编译期嵌入）
- Windows 系统托盘：tooltip、右键菜单[退出]、左键双击还原并聚焦主窗口
- 单实例模式：命名互斥量 + WM_COPYDATA，二次启动自动激活已有窗口
- 开机自启：HKCU Run 注册表读写（run key 沿用旧值），启动时以系统实际状态为准读回
- 精简模式置顶 + 隐藏任务栏（WS_EX_TOOLWINDOW + TOPMOST，Windows-only）
- CI/Release 流水线（GitHub Actions）：fmt/clippy/test + Windows release 构建；tag `v*` 触发 NSIS 安装包发布
- 设置面板交互改进：点击侧边栏外区域 / ✕ 按钮 / Escape 均可关闭抽屉（旧版仅能再点「设置」收起）

### 修复

- 启动即紧凑模式时窗口尺寸未收缩（旧版 `watch(compact)` 非 immediate 的缺口）
- 设置面板开关/滑块/主题行空白区点击误触控件、点击空白处误收抽屉

### 已知差异 / 待补

- 悬停顶栏淡入动画降级为瞬时切换（GPUI 无 CSS transition）
- OS 级 Toast 通知暂以应用内通知兜底；提示音资源缺失（旧仓库即无 mp3，当前发布版实际无声），待补 rodio + 3 个音效

## [1.0.1] - 2026-03-02

### 修复

- 修复窗口最小化恢复后navbar仍处于hover状态的问题

## [1.0.0] - 2026-02-25

### 新增

- lof-timer 首次发布
- 灵活的时间设置: 支持自定义工作时间和休息时间
- 循环模式: 可设置工作+休息的循环次数
- 环形进度条: 实时显示当前状态和进度
- 配置持久化: 使用 Tauri Plugin Store 实现配置自动保存
- 完成提醒: 倒计时结束时发送系统通知
- 主题切换: 支持多种内置主题
- 精简模式: 可切换精简界面, 减少视觉干扰
- 自动启动: 支持开机自启动
- 窗口标题: 动态显示当前状态和剩余时间
- 现代化界面: 无边框透明窗口设计
- 跨平台支持: 可在 Windows, macOS 和 Linux 上运行

### 技术细节

- 前端: Vue 3 + TypeScript + Vite + Tailwind CSS + DaisyUI + Pinia
- 后端: Rust + Tauri 2.x
- 数据存储: Tauri Plugin Store
- 通知功能: Tauri Plugin Notification
- 系统托盘: Tauri Tray Icon
- 单例模式: Tauri Plugin Single Instance
- 自动启动: Tauri Plugin Autostart

[1.0.1]: https://gitee.com/m19/lof-timer/releases/tag/v1.0.1
[1.0.0]: https://gitee.com/m19/lof-timer/releases/tag/v1.0.0
