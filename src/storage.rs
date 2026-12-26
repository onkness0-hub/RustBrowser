// SPDX-License-Identifier: MIT

//! Чтение и атомарная запись JSON-файлов данных пользователя.
//!
//! Все файлы (`settings.json`, `bookmarks.json`, `history.json`, `session.json`)
//! лежат в `%LOCALAPPDATA%\RustBrowser`. Запись идёт во временный файл рядом
//! и затем переименовывается, чтобы сбой или закрытие окна не оставили
//! полузаписанный JSON.

use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Читает JSON из файла. Если файла нет или он повреждён — возвращает
/// значение по умолчанию.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<T>(&text).ok())
        .unwrap_or_default()
}

/// Атомарно сохраняет значение в JSON-файл. Возвращает `true` при успехе.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let Ok(text) = serde_json::to_string_pretty(value) else {
        return false;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
    struct Sample {
        name: String,
        count: u32,
    }

    fn temp_path(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!(
                "rustbrowser_storage_{tag}_{}_{}",
                std::process::id(),
                nanos
            ))
            .join("data.json")
    }

    #[test]
    fn missing_file_gives_default() {
        let path = temp_path("missing");
        let sample: Sample = load_json(&path);
        assert_eq!(sample, Sample::default());
    }

    #[test]
    fn saves_and_loads_roundtrip() {
        let path = temp_path("roundtrip");
        let sample = Sample {
            name: "Книга".to_string(),
            count: 7,
        };
        assert!(save_json(&path, &sample));
        let loaded: Sample = load_json(&path);
        assert_eq!(loaded, sample);
        // Временный файл не остаётся рядом.
        assert!(!path.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn corrupt_file_gives_default() {
        let path = temp_path("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{broken").unwrap();
        let sample: Sample = load_json(&path);
        assert_eq!(sample, Sample::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
