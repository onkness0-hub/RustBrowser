// SPDX-License-Identifier: MIT

//! Закладки RustBrowser.
//!
//! Хранятся в `%LOCALAPPDATA%\RustBrowser\bookmarks.json`. Одна и та же
//! страница может быть добавлена только один раз; повторное добавление
//! возвращает уже существующую закладку.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::storage::{load_json, save_json};
use crate::url::is_web_url;

/// Сколько закладок хранится максимум (самые старые вытесняются).
pub const MAX_BOOKMARKS: usize = 2000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bookmark {
    pub id: u64,
    pub url: String,
    pub title: String,
    /// Время добавления, секунды Unix.
    pub added_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BookmarksFile {
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    items: Vec<Bookmark>,
}

/// Список закладок, новые — в начале.
#[derive(Debug, Clone, Default)]
pub struct Bookmarks {
    next_id: u64,
    items: Vec<Bookmark>,
}

impl Bookmarks {
    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn contains(&self, url: &str) -> bool {
        self.items.iter().any(|item| item.url == url)
    }

    /// Добавляет закладку. Если такая ссылка уже есть, возвращает существующую
    /// и обновляет её заголовок, если передан непустой.
    pub fn add(&mut self, url: &str, title: &str, now: u64) -> Option<Bookmark> {
        if !is_web_url(url) {
            return None;
        }
        let title = normalize_title(url, title);
        if let Some(existing) = self.items.iter_mut().find(|item| item.url == url) {
            if existing.title != title && !title.is_empty() {
                existing.title = title;
            }
            return Some(existing.clone());
        }
        self.next_id = self
            .next_id
            .max(self.items.iter().map(|item| item.id).max().unwrap_or(0))
            .saturating_add(1);
        let bookmark = Bookmark {
            id: self.next_id,
            url: url.to_string(),
            title,
            added_at: now,
        };
        self.items.insert(0, bookmark.clone());
        self.items.truncate(MAX_BOOKMARKS);
        Some(bookmark)
    }

    /// Добавляет или удаляет закладку. Возвращает `true`, если страница
    /// теперь в закладках.
    pub fn toggle(&mut self, url: &str, title: &str, now: u64) -> bool {
        if self.remove_by_url(url) {
            return false;
        }
        self.add(url, title, now).is_some()
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != before
    }

    pub fn remove_by_url(&mut self, url: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.url != url);
        self.items.len() != before
    }

    /// Загружает закладки с диска, отбрасывая повреждённые и повторные записи.
    pub fn load(path: &Path) -> Self {
        let file: BookmarksFile = load_json(path);
        let mut items: Vec<Bookmark> = Vec::new();
        for mut item in file.items {
            if item.id == 0 {
                continue;
            }
            item.url = item.url.trim().to_string();
            if !is_web_url(&item.url) || items.iter().any(|kept| kept.url == item.url) {
                continue;
            }
            item.title = normalize_title(&item.url, &item.title);
            items.push(item);
            if items.len() >= MAX_BOOKMARKS {
                break;
            }
        }
        let max_id = items.iter().map(|item| item.id).max().unwrap_or(0);
        Self {
            next_id: file.next_id.max(max_id),
            items,
        }
    }

    pub fn save(&self, path: &Path) -> bool {
        save_json(
            path,
            &BookmarksFile {
                next_id: self.next_id,
                items: self.items.clone(),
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
        .map(|host| host.strip_prefix("www.").unwrap_or(&host).to_string())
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
            "rustbrowser_bookmarks_{tag}_{}_{}.json",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn add_finds_and_removes() {
        let mut marks = Bookmarks::default();
        assert!(marks.is_empty());
        let one = marks
            .add("https://example.com/", "Example Domain", 100)
            .unwrap();
        assert_eq!(one.id, 1);
        assert_eq!(marks.len(), 1);
        assert!(marks.contains("https://example.com/"));
        assert!(!marks.contains("https://other.example/"));

        // Повторное добавление не создаёт дубль, но обновляет заголовок.
        let again = marks.add("https://example.com/", "Новое имя", 200).unwrap();
        assert_eq!(again.id, one.id);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks.items()[0].title, "Новое имя");
        assert_eq!(marks.items()[0].added_at, 100);

        assert!(marks.remove(one.id));
        assert!(!marks.remove(one.id));
        assert!(marks.is_empty());
    }

    #[test]
    fn toggle_adds_then_removes() {
        let mut marks = Bookmarks::default();
        assert!(marks.toggle("https://rust-lang.org/", "Rust", 10));
        assert!(marks.contains("https://rust-lang.org/"));
        assert!(!marks.toggle("https://rust-lang.org/", "Rust", 20));
        assert!(!marks.contains("https://rust-lang.org/"));
    }

    #[test]
    fn newest_go_first_and_bad_urls_are_ignored() {
        let mut marks = Bookmarks::default();
        assert!(marks.add("javascript:alert(1)", "x", 1).is_none());
        assert!(marks.add("about:blank", "x", 1).is_none());
        assert!(marks.is_empty());
        marks.add("https://a.example/", "A", 1);
        marks.add("https://b.example/", "", 2);
        let urls: Vec<&str> = marks.items().iter().map(|i| i.url.as_str()).collect();
        assert_eq!(urls, vec!["https://b.example/", "https://a.example/"]);
        // Пустой заголовок заменяется хостом.
        assert_eq!(marks.items()[0].title, "b.example");
    }

    #[test]
    fn limit_drops_oldest() {
        let mut marks = Bookmarks::default();
        for index in 0..(MAX_BOOKMARKS + 5) {
            marks.add(&format!("https://site{index}.example/"), "x", index as u64);
        }
        assert_eq!(marks.len(), MAX_BOOKMARKS);
        assert!(marks.contains(&format!("https://site{}.example/", MAX_BOOKMARKS + 4)));
        assert!(!marks.contains("https://site0.example/"));
    }

    #[test]
    fn save_and_load_skip_corrupt_and_duplicate_entries() {
        let path = temp_path("roundtrip");
        let mut marks = Bookmarks::default();
        marks.add("https://example.com/", "Example", 100);
        marks.add("https://rust-lang.org/", "Rust", 200);
        assert!(marks.save(&path));
        let loaded = Bookmarks::load(&path);
        assert_eq!(loaded.items(), marks.items());
        // Новый id продолжает нумерацию, не совпадая со старыми.
        let mut loaded = loaded;
        let next = loaded.add("https://crates.io/", "crates.io", 300).unwrap();
        assert!(next.id > 2);
        let _ = std::fs::remove_file(&path);

        std::fs::write(
            &path,
            r#"{"next_id":0,"items":[
                {"id":1,"url":"https://example.com/","title":"A","added_at":1},
                {"id":2,"url":"https://example.com/","title":"dup","added_at":2},
                {"id":3,"url":"javascript:alert(1)","title":"bad","added_at":3},
                {"id":4,"url":"","title":"bad","added_at":4}
            ]}"#,
        )
        .unwrap();
        let loaded = Bookmarks::load(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.items()[0].title, "A");
        let _ = std::fs::remove_file(&path);
    }
}
