// SPDX-License-Identifier: MIT

//! Сеанс браузера: какие вкладки были открыты и какая из них активна.
//!
//! Сохраняется в `%LOCALAPPDATA%\RustBrowser\session.json` при каждом
//! изменении набора вкладок и восстанавливается при следующем запуске,
//! в том числе после аварийного завершения.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::storage::{load_json, save_json};
use crate::url::is_web_url;
use crate::zoom::ZOOM_STEPS;

/// Сколько вкладок восстанавливается максимум.
pub const MAX_SESSION_TABS: usize = 30;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<SessionTab>,
    /// Индекс активной вкладки в `tabs`.
    pub active: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SessionTab {
    /// `None` — внутренняя стартовая страница («Новая вкладка»).
    pub url: Option<String>,
    /// Масштаб страницы (1.0 — 100%).
    pub zoom: f64,
}

impl SessionTab {
    pub fn web(url: &str, zoom: f64) -> Self {
        Self {
            url: Some(url.to_string()),
            zoom,
        }
    }

    pub fn blank() -> Self {
        Self {
            url: None,
            zoom: 1.0,
        }
    }
}

impl Session {
    /// Приводит сеанс в безопасный вид: только веб-адреса, разумный масштаб,
    /// не больше `MAX_SESSION_TABS` вкладок, активный индекс в пределах списка.
    pub fn sanitized(mut self) -> Self {
        self.tabs.truncate(MAX_SESSION_TABS);
        for tab in &mut self.tabs {
            let valid_url = tab
                .url
                .as_deref()
                .map(str::trim)
                .filter(|url| is_web_url(url))
                .map(str::to_string);
            tab.url = valid_url;
            if !tab.zoom.is_finite() || !ZOOM_STEPS.iter().any(|z| (z - tab.zoom).abs() < 0.005) {
                tab.zoom = 1.0;
            }
        }
        if self.tabs.is_empty() {
            self.active = 0;
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        self
    }

    /// Есть ли что восстанавливать: хотя бы одна веб-страница или лишняя
    /// стартовая вкладка. Одинокую пустую вкладку нет смысла хранить.
    pub fn has_content(&self) -> bool {
        self.tabs.iter().any(|tab| tab.url.is_some()) || self.tabs.len() > 1
    }

    pub fn load(path: &Path) -> Self {
        load_json::<Self>(path).sanitized()
    }

    pub fn save(&self, path: &Path) -> bool {
        save_json(path, self)
    }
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
            "rustbrowser_session_{tag}_{}_{}.json",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn save_load_roundtrip() {
        let path = temp_path("roundtrip");
        let session = Session {
            tabs: vec![
                SessionTab::web("https://example.com/", 1.25),
                SessionTab::blank(),
                SessionTab::web("https://rust-lang.org/", 1.0),
            ],
            active: 2,
        };
        assert!(session.save(&path));
        let loaded = Session::load(&path);
        assert_eq!(loaded, session);
        assert!(loaded.has_content());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn missing_or_corrupt_file_gives_empty_session() {
        let path = temp_path("missing");
        let session = Session::load(&path);
        assert!(session.tabs.is_empty());
        assert_eq!(session.active, 0);
        assert!(!session.has_content());

        std::fs::write(&path, "{{").unwrap();
        assert!(Session::load(&path).tabs.is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sanitize_filters_bad_data() {
        let session = Session {
            tabs: vec![
                SessionTab {
                    url: Some("https://ok.example/".into()),
                    zoom: 1.5,
                },
                SessionTab {
                    url: Some("javascript:alert(1)".into()),
                    zoom: 1.0,
                },
                SessionTab {
                    url: None,
                    zoom: 2.3,
                },
                SessionTab {
                    url: Some("https://ok2.example/".into()),
                    zoom: f64::NAN,
                },
            ],
            active: 99,
        }
        .sanitized();
        assert_eq!(session.tabs.len(), 4);
        assert_eq!(session.tabs[0].url.as_deref(), Some("https://ok.example/"));
        assert_eq!(session.tabs[1].url, None);
        assert_eq!(session.tabs[2].zoom, 1.0);
        assert_eq!(session.tabs[3].zoom, 1.0);
        assert_eq!(session.active, 3);
    }

    #[test]
    fn sanitize_limits_tab_count() {
        let tabs = (0..MAX_SESSION_TABS + 10)
            .map(|index| SessionTab::web(&format!("https://site{index}.example/"), 1.0))
            .collect();
        let session = Session { tabs, active: 5 }.sanitized();
        assert_eq!(session.tabs.len(), MAX_SESSION_TABS);
        assert_eq!(session.active, 5);
    }

    #[test]
    fn lone_blank_tab_has_no_content() {
        let session = Session {
            tabs: vec![SessionTab::blank()],
            active: 0,
        };
        assert!(!session.has_content());
        let two_blank = Session {
            tabs: vec![SessionTab::blank(), SessionTab::blank()],
            active: 0,
        };
        assert!(two_blank.has_content());
    }
}
