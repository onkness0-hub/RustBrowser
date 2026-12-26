// SPDX-License-Identifier: MIT

//! Тема оформления RustBrowser: тёмная, светлая или как в системе.

use serde::{Deserialize, Serialize};

/// Выбранная пользователем тема. Хранится в `settings.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Тёмная тема (по умолчанию, как в версии 1.0).
    #[default]
    Dark,
    /// Светлая тема.
    Light,
    /// Следовать теме Windows (при неудаче — тёмная).
    System,
}

impl Theme {
    /// Светлая ли тема должна быть показана сейчас.
    pub fn is_light(self) -> bool {
        match self {
            Self::Dark => false,
            Self::Light => true,
            Self::System => system_prefers_light(),
        }
    }
}

/// Разбирает ответ `reg query ... /v AppsUseLightTheme`:
/// строка вида `AppsUseLightTheme    REG_DWORD    0x1`.
pub fn parse_reg_dword(text: &str) -> Option<u32> {
    let line = text
        .lines()
        .find(|line| line.contains("AppsUseLightTheme") && line.contains("REG_DWORD"))?;
    let value = line.split_whitespace().last()?;
    let hex = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))?;
    u32::from_str_radix(hex, 16).ok()
}

/// Читает тему Windows: `AppsUseLightTheme = 1` означает светлую.
#[cfg(windows)]
fn system_prefers_light() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "/v",
            "AppsUseLightTheme",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match output {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout);
            parse_reg_dword(&text).is_some_and(|value| value != 0)
        }
        _ => false,
    }
}

#[cfg(not(windows))]
fn system_prefers_light() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_is_dark() {
        assert_eq!(Theme::default(), Theme::Dark);
        assert!(!Theme::Dark.is_light());
        assert!(Theme::Light.is_light());
    }

    #[test]
    fn theme_serializes_as_snake_case() {
        assert_eq!(serde_json::to_string(&Theme::Dark).unwrap(), "\"dark\"");
        assert_eq!(serde_json::to_string(&Theme::Light).unwrap(), "\"light\"");
        assert_eq!(serde_json::to_string(&Theme::System).unwrap(), "\"system\"");
        let parsed: Theme = serde_json::from_str("\"system\"").unwrap();
        assert_eq!(parsed, Theme::System);
    }

    #[test]
    fn parses_reg_query_output() {
        let light = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    AppsUseLightTheme    REG_DWORD    0x1\r\n";
        assert_eq!(parse_reg_dword(light), Some(1));
        let dark = "    AppsUseLightTheme    REG_DWORD    0x0\r\n";
        assert_eq!(parse_reg_dword(dark), Some(0));
        assert_eq!(parse_reg_dword(""), None);
        assert_eq!(parse_reg_dword("AppsUseLightTheme REG_DWORD 0xZZ"), None);
        assert_eq!(parse_reg_dword("AppsUseLightTheme REG_SZ 1"), None);
    }
}
