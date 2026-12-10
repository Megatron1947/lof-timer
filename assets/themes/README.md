# 内置主题资源

本目录的 21 个主题 JSON（共 36 套主题）来自 [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit)
仓库 `themes/` 目录（commit `38686fc`），Apache-2.0 许可（见本目录 `LICENSE`）。

crates.io 发布的 gpui-kit crate **不包含**这些文件（仅内嵌 Default Light / Default Dark），
故以源码形式复制进本项目，经 `src/themes.rs` 的 `include_str!` 编译期嵌入，
启动时通过 `ThemeRegistry::load_themes_from_str` 注册。

各主题文件的作者与出处见其内部 `author` / `url` 字段（多源自 Zed Industries 等开源主题）。

更新方式：从上游仓库重新复制 `themes/*.json` 覆盖本目录，并同步 `src/themes.rs`
的 `THEME_FILES` 列表。