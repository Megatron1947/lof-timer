//! 配置持久化 (F7): TOML → `%APPDATA%\cn.m19.lof-timer\config.toml`.
//!
//! - 字段名沿用旧 schema (camelCase: focusTime/breakTime/...), 便于一次性迁移旧 `settings.json`;
//! - 加载时对非正整数回退默认值、空主题回退 light (对齐旧版 validatePositiveNum, F7);
//! - 落盘走「同目录临时文件 + rename」原子写;
//! - 一次性迁移: 无 config.toml 且存在旧 settings.json (key=`config`) 时读取并转写新格式.
//!
//! 注意: autoStart 字段此处仅持久化开关意图; 「以系统注册表为准读回真实状态」属 P1 自启动任务.

use std::{fs, io, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};

/// 应用标识 —— 沿用旧版 (自启 run key / `%APPDATA%` 目录兼容旧版本升级, §8).
pub const APP_ID: &str = "cn.m19.lof-timer";

/// 应用配置 (F7 默认值: 25 / 5 / 4, theme=light, compact=false, sound=true).
///
/// 公共类型不暴露可变字段 (coding guides): 私有字段 + reader/builder 方法;
/// serde 序列化沿用旧 camelCase 字段名.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    /// 专注时间 (分钟), 5–60 step 5.
    focus_time: u32,
    /// 休息时间 (分钟), 5–25 step 5.
    break_time: u32,
    /// 总循环次数, 1–10.
    total_cycles: u32,
    /// gpui-kit 主题名 (P3 任务扩展为动态列表).
    theme: String,
    /// 精简模式 (P2 任务消费).
    compact: bool,
    /// 开机自启意图 (真实状态以系统注册表为准, P1 任务接入).
    auto_start: bool,
    /// 提示音开关 (F17, P4 任务消费).
    sound: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            focus_time: 25,
            break_time: 5,
            total_cycles: 4,
            theme: "light".to_string(),
            compact: false,
            auto_start: false,
            sound: true,
        }
    }
}

impl AppConfig {
    // ---- readers ----

    pub fn focus_time(&self) -> u32 {
        self.focus_time
    }
    pub fn break_time(&self) -> u32 {
        self.break_time
    }
    pub fn total_cycles(&self) -> u32 {
        self.total_cycles
    }
    pub fn theme(&self) -> &str {
        &self.theme
    }
    pub fn auto_start(&self) -> bool {
        self.auto_start
    }
    pub fn sound(&self) -> bool {
        self.sound
    }
    /// F9: 精简模式状态 (P2 任务启用).
    pub fn compact(&self) -> bool {
        self.compact
    }

    // ---- builders (设置面板联动: 变更时重建配置并落盘) ----

    pub fn with_focus_time(&self, v: u32) -> Self {
        let mut next = self.clone();
        next.focus_time = v;
        next
    }
    pub fn with_break_time(&self, v: u32) -> Self {
        let mut next = self.clone();
        next.break_time = v;
        next
    }
    pub fn with_total_cycles(&self, v: u32) -> Self {
        let mut next = self.clone();
        next.total_cycles = v;
        next
    }
    pub fn with_theme(&self, v: impl Into<String>) -> Self {
        let mut next = self.clone();
        next.theme = v.into();
        next
    }
    pub fn with_auto_start(&self, v: bool) -> Self {
        let mut next = self.clone();
        next.auto_start = v;
        next
    }
    pub fn with_sound(&self, v: bool) -> Self {
        let mut next = self.clone();
        next.sound = v;
        next
    }
    /// F9: 精简模式状态 builder (P2 任务启用).
    pub fn with_compact(&self, v: bool) -> Self {
        let mut next = self.clone();
        next.compact = v;
        next
    }

    /// 从 TOML 值宽松提取 (F7 校验语义的纯函数实现, 便于单测):
    /// 数值仅接受正整数 (u32 范围内), 否则回退默认; theme 空串回退 light;
    /// 布尔缺失/类型错误回退各自默认. 对齐旧版 `validatePositiveNum` + `|| default`.
    fn from_toml_value(value: &toml::Value) -> Self {
        let table = value.as_table();
        let mut config = Self::default();

        if let Some(table) = table {
            config.focus_time = toml_positive_int(table.get("focusTime"), 25);
            config.break_time = toml_positive_int(table.get("breakTime"), 5);
            config.total_cycles = toml_positive_int(table.get("totalCycles"), 4);
            if let Some(toml::Value::String(theme)) = table.get("theme")
                && !theme.is_empty()
            {
                config.theme = theme.clone();
            }
            if let Some(toml::Value::Boolean(v)) = table.get("compact") {
                config.compact = *v;
            }
            if let Some(toml::Value::Boolean(v)) = table.get("autoStart") {
                config.auto_start = *v;
            }
            if let Some(toml::Value::Boolean(v)) = table.get("sound") {
                config.sound = *v;
            }
        }
        config
    }

    /// 一次性迁移: 从旧 `settings.json` (Tauri store, key=`config`) 提取.
    /// JSON 数值语义对齐旧版 Number.isInteger(n) && n > 0 —— 仅接受整数值.
    fn from_legacy_json(value: &serde_json::Value) -> Self {
        let mut config = Self::default();
        let Some(config_obj) = value.get("config").and_then(|v| v.as_object()) else {
            return config;
        };

        config.focus_time = json_positive_int(config_obj.get("focusTime"), 25);
        config.break_time = json_positive_int(config_obj.get("breakTime"), 5);
        config.total_cycles = json_positive_int(config_obj.get("totalCycles"), 4);
        if let Some(serde_json::Value::String(theme)) = config_obj.get("theme")
            && !theme.is_empty()
        {
            config.theme = theme.clone();
        }
        if let Some(serde_json::Value::Bool(v)) = config_obj.get("compact") {
            config.compact = *v;
        }
        if let Some(serde_json::Value::Bool(v)) = config_obj.get("autoStart") {
            config.auto_start = *v;
        }
        if let Some(serde_json::Value::Bool(v)) = config_obj.get("sound") {
            config.sound = *v;
        }
        config
    }
}

/// TOML 正整数提取: 仅接受 u32 范围内的正整数, 否则回退默认.
fn toml_positive_int(value: Option<&toml::Value>, default: u32) -> u32 {
    match value {
        Some(toml::Value::Integer(i)) if *i > 0 && *i <= u32::MAX as i64 => *i as u32,
        _ => default,
    }
}

/// JSON 正整数提取 (旧版 validatePositiveNum 语义): 仅接受整数值且 > 0.
fn json_positive_int(value: Option<&serde_json::Value>, default: u32) -> u32 {
    match value.and_then(|v| v.as_i64()) {
        Some(i) if i > 0 && i <= u32::MAX as i64 => i as u32,
        _ => default,
    }
}

/// 配置文件路径:
/// - Windows: `%APPDATA%\cn.m19.lof-timer\config.toml` —— 与旧版 settings.json 同目录,
///   保证升级兼容并支持一次性迁移 (§8). directories crate 的 ProjectDirs 会生成
///   `<roaming>\<org>\<app>\config` 层级, 与旧路径不符, 故 Windows 直接拼 APPDATA;
/// - 其他平台 (开发环境 WSL2/Linux): directories crate → `~/.config/cn.m19.lof-timer/config.toml`.
pub fn config_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let dir = std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join(APP_ID));
    #[cfg(not(windows))]
    let dir = directories::ProjectDirs::from_path(PathBuf::from(APP_ID))
        .map(|dirs| dirs.config_dir().to_path_buf());
    dir.map(|dir| dir.join("config.toml"))
}

/// 加载配置 (F7): config.toml → 宽松解析; 不存在时尝试一次性迁移旧 settings.json
/// (转写新格式, 失败不阻塞); 均无或损坏 → 默认值 (对齐旧版 catch→default).
pub fn load(path: &Path) -> AppConfig {
    if path.exists() {
        return match fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<toml::Value>(&text) {
                Ok(value) => AppConfig::from_toml_value(&value),
                Err(e) => {
                    eprintln!("[lof-timer] 解析 config.toml 失败, 使用默认配置: {e}");
                    AppConfig::default()
                }
            },
            Err(e) => {
                eprintln!("[lof-timer] 读取 config.toml 失败, 使用默认配置: {e}");
                AppConfig::default()
            }
        };
    }

    // 一次性迁移 (可选加分项): 同目录旧 settings.json (Tauri store, key=`config`).
    let Some(parent) = path.parent() else {
        return AppConfig::default();
    };
    let legacy_path = parent.join("settings.json");
    if let Ok(text) = fs::read_to_string(&legacy_path)
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
    {
        let config = AppConfig::from_legacy_json(&json);
        // 转写新格式; 失败仅日志, 不影响本次启动.
        if let Err(e) = save(&config, path) {
            eprintln!("[lof-timer] 迁移后写入 config.toml 失败: {e}");
        }
        return config;
    }

    AppConfig::default()
}

/// 保存配置 —— 「同目录临时文件 + rename」原子写 (避免写到一半损坏).
pub fn save(config: &AppConfig, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = toml::to_string_pretty(config)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let tmp_path = path.with_extension("toml.tmp");
    fs::write(&tmp_path, &text)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matches_legacy_defaults() {
        let c = AppConfig::default();
        assert_eq!(c.focus_time(), 25);
        assert_eq!(c.break_time(), 5);
        assert_eq!(c.total_cycles(), 4);
        assert_eq!(c.theme(), "light");
        assert!(!c.compact);
        assert!(!c.auto_start());
        assert!(c.sound());
    }

    #[test]
    fn toml_value_valid_config() {
        let value = toml::from_str(
            "focusTime = 45\nbreakTime = 10\ntotalCycles = 6\ntheme = \"dark\"\ncompact = true\nautoStart = true\nsound = false\n",
        )
        .unwrap();
        let c = AppConfig::from_toml_value(&value);
        assert_eq!(c.focus_time(), 45);
        assert_eq!(c.break_time(), 10);
        assert_eq!(c.total_cycles(), 6);
        assert_eq!(c.theme(), "dark");
        assert!(c.compact);
        assert!(c.auto_start());
        assert!(!c.sound());
    }

    #[test]
    fn toml_value_invalid_fields_fall_back_to_defaults() {
        // F7: 非正整数回退默认; 空主题回退 light; 类型错误回退各自默认.
        let value = toml::from_str(
            "focusTime = -5\nbreakTime = 0\ntotalCycles = 2.5\ntheme = \"\"\ncompact = \"yes\"\nsound = 1\n",
        )
        .unwrap();
        let c = AppConfig::from_toml_value(&value);
        assert_eq!(c.focus_time(), 25);
        assert_eq!(c.break_time(), 5);
        assert_eq!(c.total_cycles(), 4);
        assert_eq!(c.theme(), "light");
        assert!(!c.compact);
        assert!(c.sound());
    }

    #[test]
    fn toml_value_missing_keys_use_defaults() {
        let value = toml::from_str("focusTime = 50\n").unwrap();
        let c = AppConfig::from_toml_value(&value);
        assert_eq!(c.focus_time(), 50);
        assert_eq!(c.break_time(), 5);
        assert_eq!(c.total_cycles(), 4);
        assert_eq!(c.theme(), "light");
    }

    #[test]
    fn legacy_json_migration() {
        // 旧 settings.json: Tauri store, key=`config`, camelCase 字段.
        let json: serde_json::Value = serde_json::from_str(
            r#"{"config":{"focusTime":30,"breakTime":10,"totalCycles":8,"theme":"dark","compact":true,"autoStart":false,"sound":false}}"#,
        )
        .unwrap();
        let c = AppConfig::from_legacy_json(&json);
        assert_eq!(c.focus_time(), 30);
        assert_eq!(c.break_time(), 10);
        assert_eq!(c.total_cycles(), 8);
        assert_eq!(c.theme(), "dark");
        assert!(c.compact);
        assert!(!c.sound());
    }

    #[test]
    fn legacy_json_invalid_values_fall_back() {
        // 旧版 Number.isInteger && >0: 小数/字符串/负数均回退默认.
        let json: serde_json::Value = serde_json::from_str(
            r#"{"config":{"focusTime":25.5,"breakTime":"abc","totalCycles":-1}}"#,
        )
        .unwrap();
        let c = AppConfig::from_legacy_json(&json);
        assert_eq!(c.focus_time(), 25);
        assert_eq!(c.break_time(), 5);
        assert_eq!(c.total_cycles(), 4);

        // 无 config key → 全默认.
        let empty: serde_json::Value = serde_json::from_str("{}").unwrap();
        assert_eq!(AppConfig::from_legacy_json(&empty), AppConfig::default());
    }

    #[test]
    fn save_load_round_trip() {
        let dir =
            std::env::temp_dir().join(format!("lof-timer-config-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        // 清理可能的残留, 保证从「无文件」开始.
        let _ = fs::remove_file(&path);

        // 无文件 → 默认值.
        assert_eq!(load(&path), AppConfig::default());

        let config = AppConfig::from_toml_value(
            &toml::from_str(
                "focusTime = 50\nbreakTime = 10\ntotalCycles = 3\ntheme = \"dark\"\nsound = false\n",
            )
            .unwrap(),
        );
        save(&config, &path).unwrap();
        assert_eq!(load(&path), config);

        // 原子写不留临时文件.
        assert!(!path.with_extension("toml.tmp").exists());

        fs::remove_file(&path).ok();
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_migrates_legacy_settings_json() {
        let dir = std::env::temp_dir().join(format!(
            "lof-timer-config-migrate-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join("settings.json");
        let path = dir.join("config.toml");
        fs::write(
            &legacy,
            r#"{"config":{"focusTime":35,"breakTime":15,"totalCycles":2,"theme":"dark","compact":false,"autoStart":false,"sound":true}}"#,
        )
        .unwrap();
        let _ = fs::remove_file(&path);

        // 无 config.toml + 有旧 settings.json → 迁移读取并转写新格式.
        let c = load(&path);
        assert_eq!(c.focus_time(), 35);
        assert_eq!(c.break_time(), 15);
        assert_eq!(c.total_cycles(), 2);
        assert_eq!(c.theme(), "dark");
        assert!(path.exists(), "迁移后应转写 config.toml");

        fs::remove_file(&legacy).ok();
        fs::remove_file(&path).ok();
        fs::remove_dir_all(&dir).ok();
    }
}
