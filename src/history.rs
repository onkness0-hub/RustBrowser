// SPDX-License-Identifier: MIT

//! История посещений RustBrowser.
//!
//! Хранится в `%LOCALAPPDATA%\RustBrowser\history.json` и никуда не
//! отправляется. Для каждой страницы остаётся одна запись (последний визит),
//! список отсортирован по времени: свежие — в начале.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::storage::{load_json, save_json};
use crate::url::is_web_url;

/// Сколько записей истории хранится максимум.
pub const MAX_HISTORY: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: u64,
    pub url: String,
    pub title: String,
    /// Время последнего визита, секунды Unix.
    pub visited_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct HistoryFile {
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    entries: Vec<HistoryEntry>,
}

/// История посещений, свежие записи — в начале.
#[derive(Debug, Clone, Default)]
pub struct History {
    next_id: u64,
    entries: Vec<HistoryEntry>,
}

impl History {
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Записывает посещение страницы. Повторный визит поднимает существующую
    /// запись наверх и обновляет время. Служебные адреса игнорируются.
    pub fn record(&mut self, url: &str, title: &str, now: u64) -> bool {
        if !is_web_url(url) {
            return false;
        }
        let title = normalize_title(url, title);
        if let Some(pos) = self.entries.iter().position(|entry| entry.url == url) {
            let mut entry = self.entries.remove(pos);
            entry.visited_at = now;
            if !title.is_empty() {
                entry.title = title;
            }
            self.entries.insert(0, entry);
            return true;
        }
        self.next_id = self
            .next_id
            .max(self.entries.iter().map(|entry| entry.id).max().unwrap_or(0))
            .saturating_add(1);
        self.entries.insert(
            0,
            HistoryEntry {
                id: self.next_id,
                url: url.to_string(),
                title,
                visited_at: now,
            },
        );
        self.entries.truncate(MAX_HISTORY);
        true
    }

    /// Обновляет заголовок уже записанной страницы (он приходит из `<title>`
    /// после события загрузки). Возвращает `true`, если что-то изменилось.
    pub fn update_title(&mut self, url: &str, title: &str) -> bool {
        let title = title.trim();
        if title.is_empty() || title == crate::tabs::NEW_TAB_TITLE {
            return false;
        }
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.url == url) else {
            return false;
        };
        if entry.title == title {
            return false;
        }
        entry.title = title.to_string();
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.id != id);
        self.entries.len() != before
    }

    /// Очищает историю. Возвращает `true`, если что-то было удалено.
    pub fn clear(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        self.entries.clear();
        true
    }

    /// Загружает историю с диска, отбрасывая повреждённые и повторные записи.
    pub fn load(path: &Path) -> Self {
        let file: HistoryFile = load_json(path);
        let mut entries: Vec<HistoryEntry> = Vec::new();
        for mut entry in file.entries {
            if entry.id == 0 {
                continue;
            }
            entry.url = entry.url.trim().to_string();
            if !is_web_url(&entry.url) || entries.iter().any(|kept| kept.url == entry.url) {
                continue;
            }
            entry.title = normalize_title(&entry.url, &entry.title);
            entries.push(entry);
            if entries.len() >= MAX_HISTORY {
                break;
            }
        }
        let max_id = entries.iter().map(|entry| entry.id).max().unwrap_or(0);
        Self {
            next_id: file.next_id.max(max_id),
            entries,
        }
    }

    pub fn save(&self, path: &Path) -> bool {
        save_json(
            path,
            &HistoryFile {
                next_id: self.next_id,
                entries: self.entries.clone(),
            },
        )
    }
}

fn normalize_title(url: &str, title: &str) -> String {
    let title = title.trim();
    if !title.is_empty() && title != crate::tabs::NEW_TAB_TITLE {
        return title.to_string();
    }
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "rustbrowser_history_{tag}_{}_{}.json",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn record_keeps_newest_first_and_dedupes() {
        let mut history = History::default();
        assert!(history.is_empty());
        assert!(history.record("https://example.com/", "Example", 100));
        assert!(history.record("https://rust-lang.org/", "Rust", 200));
        let urls: Vec<&str> = history.entries().iter().map(|e| e.url.as_str()).collect();
        assert_eq!(urls, vec!["https://rust-lang.org/", "https://example.com/"]);

        // Повторный визит поднимает запись наверх без дубля.
        assert!(history.record("https://example.com/", "Example Domain", 300));
        assert_eq!(history.len(), 2);
        assert_eq!(history.entries()[0].url, "https://example.com/");
        assert_eq!(history.entries()[0].title, "Example Domain");
        assert_eq!(history.entries()[0].visited_at, 300);
        assert_eq!(history.entries()[1].url, "https://rust-lang.org/");
    }

    #[test]
    fn non_web_urls_are_ignored_and_empty_title_uses_host() {
        let mut history = History::default();
        assert!(!history.record("about:blank", "Новая вкладка", 1));
        assert!(!history.record("javascript:alert(1)", "x", 1));
        assert!(history.is_empty());
        assert!(history.record("https://www.example.com/page", "  ", 5));
        assert_eq!(history.entries()[0].title, "www.example.com");
    }

    #[test]
    fn title_update_finds_entry() {
        let mut history = History::default();
        history.record("https://example.com/", "example.com", 1);
        assert!(history.update_title("https://example.com/", "Example Domain"));
        assert_eq!(history.entries()[0].title, "Example Domain");
        assert!(!history.update_title("https://example.com/", "Example Domain"));
        assert!(!history.update_title("https://example.com/", "   "));
        assert!(!history.update_title("https://other.example/", "Other"));
        assert!(!history.update_title("https://example.com/", crate::tabs::NEW_TAB_TITLE));
    }

    #[test]
    fn remove_and_clear() {
        let mut history = History::default();
        history.record("https://a.example/", "A", 1);
        history.record("https://b.example/", "B", 2);
        let first_id = history.entries()[0].id;
        assert!(history.remove(first_id));
        assert!(!history.remove(first_id));
        assert_eq!(history.len(), 1);
        assert!(history.clear());
        assert!(!history.clear());
        assert!(history.is_empty());
    }

    #[test]
    fn limit_drops_oldest() {
        let mut history = History::default();
        for index in 0..(MAX_HISTORY + 5) {
            history.record(&format!("https://site{index}.example/"), "x", index as u64);
        }
        assert_eq!(history.len(), MAX_HISTORY);
        assert!(
            !history
                .entries()
                .iter()
                .any(|e| e.url.contains("site0.example"))
        );
        assert!(
            history
                .entries()
                .iter()
                .any(|e| e.url.contains(&format!("site{}.example", MAX_HISTORY + 4)))
        );
    }

    #[test]
    fn save_load_roundtrip_and_corrupt_safe() {
        let path = temp_path("roundtrip");
        let mut history = History::default();
        history.record("https://example.com/", "Example", 100);
        history.record("https://rust-lang.org/", "Rust", 200);
        assert!(history.save(&path));
        let mut loaded = History::load(&path);
        assert_eq!(loaded.entries(), history.entries());
        let next = loaded.record("https://crates.io/", "crates.io", 300);
        assert!(next);
        assert!(loaded.entries()[0].id > 2);
        let _ = std::fs::remove_file(&path);

        std::fs::write(&path, "not json").unwrap();
        assert!(History::load(&path).is_empty());
        let _ = std::fs::remove_file(&path);
    }
}
