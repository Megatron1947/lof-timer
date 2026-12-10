//! P3/F8: 内置主题注册 —— 来自 longbridge/gpui-kit 仓库 themes/ 目录的 21 个主题文件
//! (共 36 套主题, Apache-2.0, 见 assets/themes/LICENSE + README.md).
//!
//! crates.io 发布的 crate 仅内嵌 Default Light / Default Dark; 本模块以 include_str!
//! 编译期嵌入全部主题 JSON, 启动时经 ThemeRegistry::load_themes_from_str 注册
//! (重名自动跳过, registry.rs:178), 设置面板的主题下拉即可动态列出全部主题.

use gpui_kit::{App, component::ThemeRegistry};

/// 全部内置主题文件内容 (编译期嵌入; 新增主题时同步 assets/themes/ 与本列表).
const THEME_FILES: &[&str] = &[
    include_str!("../assets/themes/adventure.json"),
    include_str!("../assets/themes/alduin.json"),
    include_str!("../assets/themes/asciinema.json"),
    include_str!("../assets/themes/aurora.json"),
    include_str!("../assets/themes/ayu.json"),
    include_str!("../assets/themes/catppuccin.json"),
    include_str!("../assets/themes/everforest.json"),
    include_str!("../assets/themes/fahrenheit.json"),
    include_str!("../assets/themes/flexoki.json"),
    include_str!("../assets/themes/gruvbox.json"),
    include_str!("../assets/themes/harper.json"),
    include_str!("../assets/themes/hybrid.json"),
    include_str!("../assets/themes/jellybeans.json"),
    include_str!("../assets/themes/kibble.json"),
    include_str!("../assets/themes/macos-classic.json"),
    include_str!("../assets/themes/mellifluous.json"),
    include_str!("../assets/themes/molokai.json"),
    include_str!("../assets/themes/solarized.json"),
    include_str!("../assets/themes/spaceduck.json"),
    include_str!("../assets/themes/tokyonight.json"),
    include_str!("../assets/themes/twilight.json"),
];

/// 注册全部内置主题 (单个文件解析失败仅日志, 不阻塞启动).
/// 须在 gpui_kit::init 之后、AppView::new 构建主题下拉之前调用.
pub fn register(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    for content in THEME_FILES {
        if let Err(e) = registry.load_themes_from_str(content) {
            eprintln!("[lof-timer] 加载内置主题失败: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::THEME_FILES;

    /// P3/F8: 每个嵌入文件都是非空 JSON 且含 themes 数组 (防复制遗漏/截断).
    #[test]
    fn theme_files_are_valid_json_sets() {
        assert_eq!(THEME_FILES.len(), 21);
        for content in THEME_FILES {
            let value: serde_json::Value =
                serde_json::from_str(content).expect("内置主题文件应为合法 JSON");
            let themes = value["themes"].as_array().expect("应含 themes 数组");
            assert!(!themes.is_empty(), "themes 数组不应为空");
            for theme in themes {
                assert!(theme["name"].is_string(), "每个主题应有 name 字段");
            }
        }
    }
}
