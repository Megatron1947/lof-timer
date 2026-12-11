# <img src="assets/icons/icon.png" width="32" height="32" alt="lof-timer"> lof-timer

一个基于 Rust + [gpui-kit](https://gpui-kit.com/) 开发的番茄时钟小工具，帮助你保持专注、提高工作效率。（暂时只提供 Windows 版本）

> v2.0 起前端从 Vue 3 + Tauri WebView 全面重写为纯原生 Rust（GPUI），无 JS / 无 WebView。
> 旧实现保留在 `main` 分支作为功能基线参考。

## 功能特点

- ⏰ 灵活的时间设置：专注 5–60 分钟、休息 5–25 分钟、循环 1–10 次，滑块调节
- 🔄 循环模式：专注 ⇄ 休息自动切换，休息结束累计循环计数
- 📊 双层环形进度条：内圈粗 = 当前阶段进度，外圈细 = 循环总进度，中心显示 MM:SS 与 x/y
- 💾 配置持久化：TOML 格式存于 `%APPDATA%\cn.m19.lof-timer\config.toml`，滑块改动 ~500ms 防抖落盘；首次启动自动迁移旧版 settings.json
- 🔔 完成提醒：阶段切换 / 全部完成时弹出应用内通知（OS Toast 待补）
- 🎨 主题切换：38 套内置主题（gpui-kit 默认 2 套 + 上游 DaisyUI 风格 36 套），选择即切换并落盘
- 📱 精简模式：280×135 小窗常驻，置顶 + 隐藏任务栏，仅剩倒计时与悬停顶栏
- 🚀 开机自启：HKCU Run 注册表开关，启动时以系统实际状态为准读回
- 🖥️ 系统托盘：tooltip、右键菜单[退出]、左键双击还原并聚焦主窗口
- 🔒 单实例：命名互斥量 + WM_COPYDATA，二次启动自动激活已有窗口
- 📝 动态窗口标题：暂停 / 「专注中 MM:SS」/「休息中 MM:SS」/ lof-timer
- 🎨 无边框透明窗口：点击非交互区域拖动（Windows），悬停顶栏默认隐藏、移入显示

## 应用预览

### 主界面
![主界面](screenshots/main.png)

### 设置面板
![设置面板](screenshots/settings.png)

### 精简模式
![精简模式](screenshots/compact.png)

> ⚠️ 截图来自旧版（Vue + Tauri）实现，新版 UI 布局对齐但视觉细节有差异。

## 技术栈

- **UI**：[gpui-kit](https://gpui-kit.com/) 0.13（GPUI 桌面框架，纯 Rust，无 WebView / 无 JS）
- **系统能力**：`windows` crate 直接调用 Win32 API（托盘 Shell_NotifyIcon、单实例 Mutex + WM_COPYDATA、自启注册表、置顶/隐藏任务栏），收敛在 `src/win32.rs` 适配层
- **配置存储**：`toml` + serde → `%APPDATA%\cn.m19.lof-timer\config.toml`（原子写：临时文件 + rename）
- **计时**：GPUI 异步任务定时唤醒（`cx.spawn` + `background_executor().timer(1s)`），纯逻辑状态机在 `src/timer.rs`（含单测）
- **资源嵌入**：主题 JSON / 图标经 `include_str!` / winres 编译期嵌入，单 exe 无外部依赖

## 快速开始

### 前置要求

- [Rust](https://www.rust-lang.org/)（stable，edition 2024）
- Windows：MSVC 工具链（Visual Studio Build Tools）即可 `cargo run`
- Linux / WSL2 开发环境：见 [`AGENTS.md`](AGENTS.md) §6 系统依赖清单（GUI 经 WSLg 显示）

### 安装与运行

```bash
git clone https://github.com/Megatron1947/lof-timer.git
cd lof-timer

# 开发模式运行
cargo run

# Release 构建 (产物: target/release/lof-timer.exe)
cargo build --release

# 测试 / 代码检查
cargo test
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
```

### 安装包构建（Windows）

仓库提供 NSIS 与 MSI（WiX）两套打包脚本：

```powershell
.\build-installer.ps1            # NSIS + MSI 两种安装包
.\build-installer.ps1 -Nsis      # 仅 NSIS (产物: target\release\lof-timer-installer.exe)
.\build-installer.ps1 -Msi       # 仅 MSI   (产物: target\wix\lof-timer.msi)
```

依赖：NSIS 3.x（含 SimpChinese.nlf 语言包）、WiX 3.14；可用 `-NsisDir` / `-WixDir` 或环境变量 `NSISDIR` / `WIX` 指定路径。版本号缺省取 `Cargo.toml`，CI 中由 tag `v*` 注入。

## CI / 发布

[`.github/workflows/ci.yml`](.github/workflows/ci.yml)：

- **push / PR**：fmt + clippy（`-D warnings`）+ test（Linux runner）→ Windows release 构建，裸 exe 上传为 artifact
- **tag `v*`**：上述检查通过后构建 NSIS 安装包，连同裸 exe 一并发布到 GitHub Release

应用标识沿用 `cn.m19.lof-timer`，与旧版（Tauri）的自启项 / `%APPDATA%` 数据目录兼容，可直接覆盖升级。

## 项目结构

```
lof-timer/
├── src/
│   ├── main.rs            # 应用入口: 单实例检测 → gpui_kit::application → 窗口/托盘装配
│   ├── app_view.rs        # 主视图: 布局/设置面板/悬停顶栏/通知/主题装填
│   ├── timer.rs           # 计时状态机 (纯逻辑, 11+ 单测): 阶段切换/暂停恢复/clamp
│   ├── config.rs          # 配置持久化: TOML 读写 + 宽松校验 + 旧 JSON 迁移 (8 单测)
│   ├── radial_progress.rs # 双层环形进度条自定义元素 (Arc/ArcData + canvas)
│   ├── themes.rs          # 36 套上游主题 JSON 编译期嵌入注册
│   └── win32.rs           # Windows 适配层: 置顶/隐藏任务栏、单实例、托盘、自启
├── assets/
│   ├── icons/             # 应用图标 (icon.ico / png 系列 + 2048px 源图)
│   ├── themes/            # 上游 gpui-kit 主题 JSON (Apache-2.0, 含 LICENSE)
│   └── audio/             # ⚠️ 提示音资源待补 (选音标准见 README)
├── installer/lof-timer.nsi  # NSIS 安装脚本
├── wix/main.wxs             # MSI (WiX) 模板
├── build-installer.ps1      # 安装包构建脚本
└── .github/workflows/ci.yml # CI / Release 流水线
```

## 使用说明

1. **设置时间**：点击右侧「设置」按钮，通过滑块调整专注时间、休息时间和循环次数
2. **开始计时**：点击「开始」按钮启动番茄时钟，进入专注模式
3. **暂停/继续**：计时过程中可随时暂停或继续（恢复后回到原阶段）
4. **重置**：点击「重置」按钮重新开始新的番茄循环
5. **查看进度**：内圈粗环显示当前阶段进度，外圈细环显示整体循环进度
6. **状态指示**：环形上方显示当前状态（就绪 / 专注中 / 休息中 / 暂停 / 结束）
7. **主题切换**：设置面板下拉选择主题，即时生效并保存
8. **精简模式**：悬停顶栏「切换模式」按钮进入 280×135 常驻小窗
9. **开机自启**：设置面板开关控制（以系统注册表实际状态为准）
10. **窗口标题**：动态显示当前状态和剩余时间

## 开发指南

- 开发规范、迁移 TODO、API 核实清单见 [`AGENTS.md`](AGENTS.md)
- 代码风格：rustfmt + clippy `-D warnings`；中文注释沿用项目习惯
- 测试策略：纯逻辑单测（状态机 / 配置校验 / 进度计算）+ `#[gpui_kit::test]` UI 集成测试

## 贡献

欢迎提交 Issue 和 Pull Request 来帮助改进这个项目！

### 开发流程

1. Fork 本仓库
2. 创建特性分支 (`git checkout -b feature/amazing-feature`)
3. 提交更改 (`git commit -m 'Add some amazing feature'`)
4. 推送到分支 (`git push origin feature-amazing-feature`)
5. 打开 Pull Request

## 许可证

本项目采用 MIT 许可证 —— 详见 [LICENSE](LICENSE) 文件。
内嵌主题资源来自 gpui-kit 上游仓库，采用 Apache-2.0（见 `assets/themes/LICENSE`）。

## 致谢

- [gpui-kit](https://gpui-kit.com/) / [GPUI](https://github.com/zed-industries/zed) —— 原生 Rust UI 框架
- [Tauri](https://tauri.app/)、[Vue 3](https://vuejs.org/)、[Tailwind CSS](https://tailwindcss.com/)、[DaisyUI](https://daisyui.com/)、[Pinia](https://pinia.vuejs.org/) —— v1.x（main 分支）技术栈

---

享受专注的乐趣！🎉