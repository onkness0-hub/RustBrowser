// SPDX-License-Identifier: MIT

//! Загрузки RustBrowser.
//!
//! Список хранится в `%LOCALAPPDATA%\RustBrowser\downloads.json`, свежие
//! записи — в начале. Файл читается и пишется по образцу остальных данных
//! браузера (`storage.rs`), хранится не больше `MAX_DOWNLOADS` записей.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::storage::{load_json, save_json};

/// Сколько записей о загрузках хранится максимум.
pub const MAX_DOWNLOADS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DownloadItem {
    pub id: u64,
    pub filename: String,
    pub url: String,
    pub received: u64,
    pub total: Option<u64>,
    /// `"downloading"`, `"done"` или `"error"`.
    pub status: String,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DownloadsFile {
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    items: Vec<DownloadItem>,
}

/// Список загрузок, свежие записи — в начале.
#[derive(Debug, Clone, Default)]
pub struct Downloads {
    /// Последний выданный id (как `next_id` в истории и закладках).
    next_id: u64,
    items: Vec<DownloadItem>,
}

impl Downloads {
    pub fn items(&self) -> &[DownloadItem] {
        &self.items
    }

    /// Последний выданный id; следующий будет `next_id + 1`.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn get(&self, id: u64) -> Option<&DownloadItem> {
        self.items.iter().find(|item| item.id == id)
    }

    /// Добавляет начавшуюся загрузку в начало списка.
    pub fn start(
        &mut self,
        id: u64,
        url: &str,
        path: Option<&str>,
        received: u64,
        total: Option<u64>,
    ) -> bool {
        if id == 0 || self.items.iter().any(|item| item.id == id) {
            return false;
        }
        let path = path.filter(|path| !path.is_empty()).map(str::to_string);
        // WebView2 может автоматически повторять прерванную загрузку, и каждая
        // попытка приходит как новая. Заменяем незавершённую запись с тем же
        // адресом и путём, чтобы одна загрузка не превращалась в несколько.
        if let Some(collapse_path) = path.as_deref() {
            self.items.retain(|item| {
                !(item.status != "done"
                    && item.url.as_str() == url
                    && item.path.as_deref() == Some(collapse_path))
            });
        }
        let item = DownloadItem {
            id,
            filename: filename_for(path.as_deref().unwrap_or_default(), url),
            url: url.to_string(),
            received,
            total: normalize_total(total),
            status: "downloading".to_string(),
            path,
        };
        self.next_id = self.next_id.max(id);
        self.items.insert(0, item);
        self.items.truncate(MAX_DOWNLOADS);
        true
    }

    /// Обновляет прогресс активной загрузки. Возвращает `true`, если запись
    /// изменилась.
    pub fn update_progress(&mut self, id: u64, received: u64, total: Option<u64>) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        let total = normalize_total(total);
        let changed = item.received != received || item.total != total;
        item.received = received;
        item.total = total;
        changed
    }

    /// Переводит загрузку в итоговое состояние (`"done"` или `"error"`) и
    /// сохраняет фактический путь файла, если он известен.
    pub fn finish(
        &mut self,
        id: u64,
        received: u64,
        total: Option<u64>,
        path: Option<&str>,
        status: &str,
    ) -> bool {
        let status = match status {
            "done" | "error" | "downloading" => status,
            _ => "error",
        };
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        let mut changed = false;
        if item.received != received {
            item.received = received;
            changed = true;
        }
        if let Some(total) = normalize_total(total)
            && item.total != Some(total)
        {
            item.total = Some(total);
            changed = true;
        }
        if let Some(path) = path.filter(|path| !path.is_empty())
            && item.path.as_deref() != Some(path)
        {
            item.path = Some(path.to_string());
            changed = true;
        }
        if item.status != status {
            item.status = status.to_string();
            changed = true;
        }
        changed
    }

    /// Удаляет завершённые и неудавшиеся загрузки, оставляя активные.
    pub fn clear_finished(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.status == "downloading");
        self.items.len() != before
    }

    /// Загружает список с диска, отбрасывая повреждённые и повторные записи.
    pub fn load(path: &Path) -> Self {
        let file: DownloadsFile = load_json(path);
        let mut items: Vec<DownloadItem> = Vec::new();
        for mut item in file.items {
            if item.id == 0 || items.iter().any(|kept| kept.id == item.id) {
                continue;
            }
            item.url = item.url.trim().to_string();
            item.total = normalize_total(item.total);
            item.path = item
                .path
                .map(|path| path.trim().to_string())
                .filter(|path| !path.is_empty());
            item.filename = if item.filename.trim().is_empty() {
                filename_for(item.path.as_deref().unwrap_or_default(), &item.url)
            } else {
                item.filename.trim().to_string()
            };
            if !matches!(item.status.as_str(), "downloading" | "done" | "error") {
                item.status = "error".to_string();
            }
            items.push(item);
            if items.len() >= MAX_DOWNLOADS {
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
            &DownloadsFile {
                next_id: self.next_id,
                items: self.items.clone(),
            },
        )
    }
}

fn normalize_total(total: Option<u64>) -> Option<u64> {
    total.filter(|total| *total > 0)
}

/// Имя файла из пути сохранения, а если пути ещё нет — из адреса.
fn filename_for(path: &str, url: &str) -> String {
    if let Some(name) = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
    {
        return name.to_string();
    }
    if let Ok(parsed) = url::Url::parse(url)
        && let Some(name) = parsed
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .filter(|name| !name.is_empty())
    {
        return name.to_string();
    }
    "download".to_string()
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
            "rustbrowser_downloads_{tag}_{}_{}.json",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn start_adds_newest_first_and_updates_progress() {
        let mut downloads = Downloads::default();
        assert!(downloads.start(
            1,
            "https://example.com/files/report.pdf",
            Some(r"C:\Users\me\Downloads\report.pdf"),
            0,
            None
        ));
        assert_eq!(downloads.items().len(), 1);
        assert_eq!(downloads.next_id(), 1);
        let item = &downloads.items()[0];
        assert_eq!(item.filename, "report.pdf");
        assert_eq!(item.status, "downloading");
        assert_eq!(
            item.path.as_deref(),
            Some(r"C:\Users\me\Downloads\report.pdf")
        );

        assert!(downloads.start(
            2,
            "https://example.com/archive.zip",
            Some(r"C:\Users\me\Downloads\archive.zip"),
            0,
            Some(0)
        ));
        assert_eq!(downloads.items()[0].id, 2);
        assert_eq!(downloads.items()[0].filename, "archive.zip");
        assert_eq!(downloads.items()[0].total, None);
        assert_eq!(downloads.next_id(), 2);

        assert!(downloads.update_progress(2, 512, Some(2048)));
        assert!(!downloads.update_progress(2, 512, Some(2048)));
        assert_eq!(downloads.items()[0].received, 512);
        assert_eq!(downloads.items()[0].total, Some(2048));
        assert!(!downloads.update_progress(99, 1, Some(2)));
    }

    #[test]
    fn finish_sets_status_and_path() {
        let mut downloads = Downloads::default();
        downloads.start(1, "https://example.com/a.bin", None, 0, None);
        assert!(downloads.finish(1, 1000, Some(1000), Some(r"C:\Downloads\a.bin"), "done"));
        let item = downloads.get(1).unwrap();
        assert_eq!(item.status, "done");
        assert_eq!(item.received, 1000);
        assert_eq!(item.total, Some(1000));
        assert_eq!(item.path.as_deref(), Some(r"C:\Downloads\a.bin"));
        assert!(!downloads.finish(1, 1000, Some(1000), Some(r"C:\Downloads\a.bin"), "done"));

        downloads.start(2, "https://example.com/b.bin", None, 0, None);
        assert!(downloads.finish(2, 10, None, None, "error"));
        assert_eq!(downloads.get(2).unwrap().status, "error");
        assert!(!downloads.finish(99, 0, None, None, "done"));
    }

    #[test]
    fn clear_finished_keeps_active_downloads() {
        let mut downloads = Downloads::default();
        downloads.start(1, "https://example.com/a.bin", None, 0, None);
        downloads.start(2, "https://example.com/b.bin", None, 0, None);
        downloads.start(3, "https://example.com/c.bin", None, 0, None);
        downloads.finish(1, 10, Some(10), None, "done");
        downloads.finish(2, 5, Some(10), None, "error");
        assert!(downloads.clear_finished());
        assert_eq!(downloads.items().len(), 1);
        assert_eq!(downloads.items()[0].id, 3);
        assert!(!downloads.clear_finished());
    }

    #[test]
    fn limit_drops_oldest() {
        let mut downloads = Downloads::default();
        for id in 1..=(MAX_DOWNLOADS as u64 + 5) {
            assert!(downloads.start(id, "https://example.com/f.bin", None, 0, None));
        }
        assert_eq!(downloads.items().len(), MAX_DOWNLOADS);
        assert!(downloads.get(1).is_none());
        assert!(downloads.get(5).is_none());
        assert!(downloads.get(6).is_some());
        assert!(downloads.get(MAX_DOWNLOADS as u64 + 5).is_some());
        assert_eq!(downloads.items()[0].id, MAX_DOWNLOADS as u64 + 5);
    }

    #[test]
    fn retry_replaces_unfinished_entry_but_not_done_one() {
        let mut downloads = Downloads::default();
        let url = "https://example.com/files/a.bin";
        let path = Some(r"C:\Downloads\a.bin");
        downloads.start(1, url, path, 0, Some(100));
        downloads.finish(1, 10, Some(100), path, "error");
        // Повторная попытка после ошибки заменяет запись, а не добавляет новую.
        assert!(downloads.start(2, url, path, 0, Some(100)));
        assert_eq!(downloads.items().len(), 1);
        assert_eq!(downloads.items()[0].id, 2);
        assert_eq!(downloads.items()[0].status, "downloading");
        assert_eq!(downloads.next_id(), 2);

        // Другой путь — это другая загрузка, её не трогаем.
        assert!(downloads.start(3, url, Some(r"C:\Downloads\a (1).bin"), 0, Some(100)));
        assert_eq!(downloads.items().len(), 2);

        // Повторная попытка заменяет свою запись, даже если между попытками
        // началась другая загрузка.
        assert!(downloads.start(5, "https://example.com/other.bin", None, 0, None));
        assert!(downloads.start(6, url, path, 0, Some(100)));
        assert_eq!(downloads.items().len(), 3);
        assert_eq!(downloads.items()[0].id, 6);
        assert!(downloads.get(2).is_none());
        assert_eq!(downloads.items()[1].id, 5);
        assert_eq!(downloads.items()[2].id, 3);

        // Завершённую загрузку повторный клик не заменяет.
        downloads.finish(3, 100, Some(100), Some(r"C:\Downloads\a (1).bin"), "done");
        assert!(downloads.start(4, url, Some(r"C:\Downloads\a (1).bin"), 0, Some(100)));
        assert_eq!(downloads.items().len(), 4);
        assert_eq!(downloads.items()[0].id, 4);
        assert_eq!(downloads.items()[1].id, 6);
        assert_eq!(downloads.items()[2].id, 5);
        assert_eq!(downloads.items()[3].id, 3);
        assert_eq!(downloads.items()[3].status, "done");
    }

    #[test]
    fn filename_falls_back_to_url_or_default() {
        assert_eq!(
            filename_for(
                r"C:\Users\me\Downloads\file name.zip",
                "https://example.com/x"
            ),
            "file name.zip"
        );
        assert_eq!(
            filename_for("", "https://example.com/files/report.pdf?token=1"),
            "report.pdf"
        );
        assert_eq!(filename_for("", "https://example.com/"), "download");
        assert_eq!(filename_for("", "not a url"), "download");
    }

    #[test]
    fn save_load_roundtrip_keeps_next_id() {
        let path = temp_path("roundtrip");
        let mut downloads = Downloads::default();
        downloads.start(
            4,
            "https://example.com/files/a.bin",
            Some(r"C:\Downloads\a.bin"),
            10,
            Some(100),
        );
        downloads.finish(4, 100, Some(100), Some(r"C:\Downloads\a.bin"), "done");
        downloads.start(
            5,
            "https://example.com/files/b.bin",
            Some(r"C:\Downloads\b.bin"),
            0,
            None,
        );
        assert!(downloads.save(&path));
        let loaded = Downloads::load(&path);
        assert_eq!(loaded.items(), downloads.items());
        assert_eq!(loaded.next_id(), 5);
        let mut loaded = loaded;
        assert!(loaded.start(6, "https://example.com/c.bin", None, 0, None));
        assert_eq!(loaded.next_id(), 6);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn corrupt_or_old_file_loads_safely() {
        let path = temp_path("corrupt");
        std::fs::write(&path, "{broken").unwrap();
        assert!(Downloads::load(&path).items().is_empty());
        let _ = std::fs::remove_file(&path);

        let path = temp_path("sanitize");
        std::fs::write(
            &path,
            r#"{
              "next_id": 1,
              "items": [
                {"id": 0, "filename": "bad", "url": "https://example.com/", "received": 0, "total": null, "status": "done", "path": null},
                {"id": 2, "filename": "  ", "url": "https://example.com/a.pdf", "received": 7, "total": 0, "status": "weird", "path": "  "},
                {"id": 2, "filename": "dup", "url": "https://example.com/b.pdf", "received": 0, "total": null, "status": "done", "path": null}
              ]
            }"#,
        )
        .unwrap();
        let loaded = Downloads::load(&path);
        assert_eq!(loaded.items().len(), 1);
        let item = &loaded.items()[0];
        assert_eq!(item.id, 2);
        assert_eq!(item.filename, "a.pdf");
        assert_eq!(item.total, None);
        assert_eq!(item.status, "error");
        assert_eq!(item.path, None);
        assert_eq!(loaded.next_id(), 2);
        let _ = std::fs::remove_file(&path);
    }
}
