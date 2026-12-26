// SPDX-License-Identifier: MIT

//! Состояние вкладок без привязки к GUI.
//!
//! Здесь только данные: какие вкладки открыты, какая активна, заголовок, адрес,
//! признаки «новая вкладка» и «загружается». Создание и удаление самих WebView
//! живёт в `main.rs`.

use crate::url::is_web_url;

pub const NEW_TAB_TITLE: &str = "Новая вкладка";

#[derive(Debug, Clone, PartialEq)]
pub struct TabMeta {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub is_new_tab: bool,
    pub loading: bool,
    /// Масштаб страницы: 1.0 — 100%.
    pub zoom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseOutcome {
    /// Вкладки с таким id нет.
    NotFound,
    /// Вкладка закрыта; `new_active` задан, если сменилась активная вкладка.
    Closed { new_active: Option<u64> },
    /// Закрыта последняя вкладка — вместо неё создана пустая новая.
    ReplacedWithNew { new_tab: u64 },
}

/// Закрытая вкладка, которую можно вернуть через Ctrl+Shift+T.
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedTab {
    pub url: String,
    pub zoom: f64,
}

/// Сколько закрытых вкладок помнится для повторного открытия.
pub const MAX_CLOSED_TABS: usize = 20;

#[derive(Debug, Default)]
pub struct TabStore {
    tabs: Vec<TabMeta>,
    active: Option<u64>,
    next_id: u64,
    /// Стек недавно закрытых веб-вкладок (последняя — в конце).
    closed: Vec<ClosedTab>,
}

impl TabStore {
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
            next_id: 1,
            closed: Vec::new(),
        }
    }

    pub fn tabs(&self) -> &[TabMeta] {
        &self.tabs
    }

    pub fn active_id(&self) -> Option<u64> {
        self.active
    }

    pub fn active(&self) -> Option<&TabMeta> {
        let id = self.active?;
        self.get(id)
    }

    pub fn get(&self, id: u64) -> Option<&TabMeta> {
        self.tabs.iter().find(|t| t.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut TabMeta> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Открывает вкладку и делает её активной.
    ///
    /// `url = None` — внутренняя стартовая страница, `Some(url)` — сразу веб-адрес.
    pub fn open_new_tab(&mut self, url: Option<&str>) -> u64 {
        self.open_with_zoom(url, 1.0)
    }

    /// Открывает вкладку с заданным масштабом (используется при восстановлении
    /// сеанса и дублировании вкладки). Некорректный масштаб заменяется на 100%.
    pub fn open_with_zoom(&mut self, url: Option<&str>, zoom: f64) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        let tab = match url {
            Some(url) => TabMeta {
                id,
                title: String::new(),
                url: url.to_string(),
                is_new_tab: false,
                loading: true,
                zoom,
            },
            None => TabMeta {
                id,
                title: NEW_TAB_TITLE.to_string(),
                url: String::new(),
                is_new_tab: true,
                loading: false,
                zoom: 1.0,
            },
        };
        self.tabs.push(tab);
        self.active = Some(id);
        id
    }

    /// Достаёт последнюю закрытую веб-вкладку (для Ctrl+Shift+T).
    pub fn take_closed(&mut self) -> Option<ClosedTab> {
        self.closed.pop()
    }

    /// Убирает вкладку из списка, не создавая замену и не запоминая её
    /// в стеке закрытых (нужно, если WebView вкладки не удалось создать).
    pub fn discard(&mut self, id: u64) {
        let Some(pos) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        self.tabs.remove(pos);
        if self.active == Some(id) {
            self.active = self
                .tabs
                .get(pos)
                .or_else(|| self.tabs.last())
                .map(|tab| tab.id);
        }
    }

    /// Закрывает все вкладки, кроме `keep`. Возвращает id закрытых вкладок.
    pub fn close_others(&mut self, keep: u64) -> Vec<u64> {
        if self.get(keep).is_none() {
            return Vec::new();
        }
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|tab| tab.id != keep)
            .map(|tab| tab.id)
            .collect();
        for id in &ids {
            self.close(*id);
        }
        self.active = Some(keep);
        ids
    }

    /// Переключает активную вкладку. Возвращает `true`, если активная вкладка изменилась.
    pub fn activate(&mut self, id: u64) -> bool {
        if self.active == Some(id) || self.get(id).is_none() {
            return false;
        }
        self.active = Some(id);
        true
    }

    /// Переключает на вкладку с индексом `index` (с нуля). Возвращает `true` при смене.
    pub fn select_index(&mut self, index: usize) -> bool {
        let Some(tab) = self.tabs.get(index) else {
            return false;
        };
        let id = tab.id;
        self.activate(id)
    }

    /// Переключает на последнюю вкладку (Ctrl+9).
    pub fn select_last(&mut self) -> bool {
        match self.tabs.last() {
            Some(tab) => {
                let id = tab.id;
                self.activate(id)
            }
            None => false,
        }
    }

    /// Сдвигает активную вкладку по кругу: `delta = 1` — вправо, `-1` — влево.
    /// Возвращает id новой активной вкладки.
    pub fn cycle(&mut self, delta: i32) -> Option<u64> {
        if self.tabs.is_empty() {
            return None;
        }
        let len = self.tabs.len() as i32;
        let current = self
            .active
            .and_then(|id| self.tabs.iter().position(|t| t.id == id))
            .unwrap_or(0) as i32;
        let next = (current + delta).rem_euclid(len) as usize;
        let id = self.tabs[next].id;
        self.active = Some(id);
        Some(id)
    }

    /// Закрывает вкладку. Если это была последняя вкладка, создаёт вместо неё пустую.
    pub fn close(&mut self, id: u64) -> CloseOutcome {
        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return CloseOutcome::NotFound;
        };
        let was_active = self.active == Some(id);
        let closed = self.tabs.remove(pos);
        if !closed.is_new_tab && is_web_url(&closed.url) {
            self.closed.push(ClosedTab {
                url: closed.url,
                zoom: closed.zoom,
            });
            if self.closed.len() > MAX_CLOSED_TABS {
                self.closed.remove(0);
            }
        }

        if self.tabs.is_empty() {
            let new_tab = self.open_new_tab(None);
            return CloseOutcome::ReplacedWithNew { new_tab };
        }

        if was_active {
            // Справа от закрытой, иначе слева.
            let new_pos = pos.min(self.tabs.len() - 1);
            let new_active = self.tabs[new_pos].id;
            self.active = Some(new_active);
            CloseOutcome::Closed {
                new_active: Some(new_active),
            }
        } else {
            CloseOutcome::Closed { new_active: None }
        }
    }

    /// Началась навигация на веб-адрес: обновляет адрес и включает признак загрузки.
    /// Возвращает `true`, если данные вкладки изменились.
    pub fn navigate(&mut self, id: u64, url: &str) -> bool {
        if !is_web_url(url) {
            return false;
        }
        let Some(tab) = self.get_mut(id) else {
            return false;
        };
        let mut changed = false;
        if tab.url != url {
            tab.url = url.to_string();
            changed = true;
        }
        if tab.is_new_tab {
            tab.is_new_tab = false;
            changed = true;
        }
        if !tab.loading {
            tab.loading = true;
            changed = true;
        }
        if tab.title.is_empty() || tab.title == NEW_TAB_TITLE {
            let fallback = host_label(url);
            if tab.title != fallback {
                tab.title = fallback;
                changed = true;
            }
        }
        changed
    }

    /// Страница загружена: фиксирует итоговый адрес и снимает признак загрузки.
    pub fn load_finished(&mut self, id: u64, url: &str) -> bool {
        let mut changed = self.navigate(id, url);
        changed |= self.set_loading(id, false);
        changed
    }

    /// Вкладка вернулась на внутреннюю стартовую страницу (например, кнопкой «Назад»).
    /// Возвращает `true`, если данные вкладки изменились.
    pub fn restore_new_tab(&mut self, id: u64) -> bool {
        let Some(tab) = self.get_mut(id) else {
            return false;
        };
        let mut changed = false;
        if !tab.is_new_tab {
            tab.is_new_tab = true;
            changed = true;
        }
        if !tab.url.is_empty() {
            tab.url.clear();
            changed = true;
        }
        if tab.loading {
            tab.loading = false;
            changed = true;
        }
        if tab.title != NEW_TAB_TITLE {
            tab.title = NEW_TAB_TITLE.to_string();
            changed = true;
        }
        changed
    }

    pub fn set_loading(&mut self, id: u64, loading: bool) -> bool {
        match self.get_mut(id) {
            Some(tab) if tab.loading != loading => {
                tab.loading = loading;
                true
            }
            _ => false,
        }
    }

    /// Устанавливает масштаб вкладки. Возвращает `true`, если он изменился.
    pub fn set_zoom(&mut self, id: u64, zoom: f64) -> bool {
        if !zoom.is_finite() || zoom <= 0.0 {
            return false;
        }
        match self.get_mut(id) {
            Some(tab) if (tab.zoom - zoom).abs() > f64::EPSILON => {
                tab.zoom = zoom;
                true
            }
            _ => false,
        }
    }

    /// Устанавливает заголовок страницы. Пустой/пробельный заголовок игнорируется.
    /// Возвращает `true`, если заголовок изменился.
    pub fn set_title(&mut self, id: u64, title: &str) -> bool {
        let title = title.trim();
        if title.is_empty() {
            return false;
        }
        match self.get_mut(id) {
            Some(tab) if tab.title != title => {
                tab.title = title.to_string();
                true
            }
            _ => false,
        }
    }
}

/// Короткий заголовок по URL, пока страница не сообщила свой `<title>`.
fn host_label(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .map(|host| host.strip_prefix("www.").unwrap_or(&host).to_string())
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| NEW_TAB_TITLE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_store_is_empty() {
        let store = TabStore::new();
        assert!(store.tabs().is_empty());
        assert_eq!(store.active_id(), None);
        assert_eq!(store.active(), None);
    }

    #[test]
    fn open_new_tab_page() {
        let mut store = TabStore::new();
        let id = store.open_new_tab(None);
        assert_eq!(id, 1);
        assert_eq!(store.active_id(), Some(1));
        let tab = store.active().unwrap();
        assert_eq!(tab.title, NEW_TAB_TITLE);
        assert!(tab.is_new_tab);
        assert!(!tab.loading);
        assert_eq!(tab.url, "");
    }

    #[test]
    fn open_url_tab_becomes_active() {
        let mut store = TabStore::new();
        let first = store.open_new_tab(None);
        let second = store.open_new_tab(Some("https://example.com"));
        assert_eq!(second, 2);
        assert_eq!(store.active_id(), Some(2));
        let tab = store.get(second).unwrap();
        assert_eq!(tab.url, "https://example.com");
        assert!(!tab.is_new_tab);
        assert!(tab.loading);
        assert_eq!(first, 1);
    }

    #[test]
    fn ids_are_unique_and_increasing() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        let b = store.open_new_tab(None);
        let c = store.open_new_tab(None);
        assert!(a < b && b < c);
    }

    #[test]
    fn activate_switches_and_ignores_unknown() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        let b = store.open_new_tab(None);
        assert_eq!(store.active_id(), Some(b));
        assert!(store.activate(a));
        assert_eq!(store.active_id(), Some(a));
        assert!(!store.activate(a));
        assert!(!store.activate(999));
        assert_eq!(store.active_id(), Some(a));
    }

    #[test]
    fn cycle_wraps_in_both_directions() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        let b = store.open_new_tab(None);
        let c = store.open_new_tab(None);
        assert_eq!(store.cycle(1), Some(a));
        assert_eq!(store.cycle(1), Some(b));
        assert_eq!(store.cycle(1), Some(c));
        assert_eq!(store.cycle(-1), Some(b));
        assert_eq!(store.cycle(-1), Some(a));
        assert_eq!(store.cycle(-1), Some(c));
    }

    #[test]
    fn select_by_index_and_last() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        let b = store.open_new_tab(None);
        let c = store.open_new_tab(None);
        assert!(store.select_index(0));
        assert_eq!(store.active_id(), Some(a));
        assert!(!store.select_index(9));
        assert_eq!(store.active_id(), Some(a));
        assert!(store.select_index(1));
        assert_eq!(store.active_id(), Some(b));
        assert!(store.select_last());
        assert_eq!(store.active_id(), Some(c));
        assert!(!store.select_last());
    }

    #[test]
    fn close_inactive_keeps_active() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        let b = store.open_new_tab(None);
        assert_eq!(store.close(a), CloseOutcome::Closed { new_active: None });
        assert_eq!(store.active_id(), Some(b));
        assert!(store.get(a).is_none());
    }

    #[test]
    fn close_active_prefers_right_neighbor() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        let b = store.open_new_tab(None);
        let c = store.open_new_tab(None);
        store.activate(b);
        assert_eq!(
            store.close(b),
            CloseOutcome::Closed {
                new_active: Some(c)
            }
        );
        assert_eq!(store.active_id(), Some(c));
        assert_eq!(
            store.tabs().iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![a, c]
        );
    }

    #[test]
    fn close_last_tab_in_row_activates_left_neighbor() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        let b = store.open_new_tab(None);
        let c = store.open_new_tab(None);
        assert_eq!(
            store.close(c),
            CloseOutcome::Closed {
                new_active: Some(b)
            }
        );
        assert_eq!(store.active_id(), Some(b));
        assert_eq!(
            store.close(b),
            CloseOutcome::Closed {
                new_active: Some(a)
            }
        );
        assert_eq!(store.active_id(), Some(a));
    }

    #[test]
    fn close_only_tab_creates_fresh_new_tab() {
        let mut store = TabStore::new();
        let old = store.open_new_tab(None);
        let outcome = store.close(old);
        let CloseOutcome::ReplacedWithNew { new_tab } = outcome else {
            panic!("ожидалась новая вкладка вместо последней, получено {outcome:?}");
        };
        assert_ne!(new_tab, old);
        assert_eq!(store.active_id(), Some(new_tab));
        assert_eq!(store.tabs().len(), 1);
        let tab = store.get(new_tab).unwrap();
        assert!(tab.is_new_tab);
        assert_eq!(tab.title, NEW_TAB_TITLE);
    }

    #[test]
    fn close_unknown_is_not_found() {
        let mut store = TabStore::new();
        store.open_new_tab(None);
        assert_eq!(store.close(42), CloseOutcome::NotFound);
        assert_eq!(store.tabs().len(), 1);
    }

    #[test]
    fn navigation_updates_url_and_loading() {
        let mut store = TabStore::new();
        let id = store.open_new_tab(None);
        assert!(store.navigate(id, "https://www.example.com/page"));
        let tab = store.get(id).unwrap();
        assert_eq!(tab.url, "https://www.example.com/page");
        assert!(!tab.is_new_tab);
        assert!(tab.loading);
        assert_eq!(tab.title, "example.com");

        assert!(!store.navigate(id, "https://www.example.com/page"));
        assert!(store.load_finished(id, "https://www.example.com/redirected"));
        let tab = store.get(id).unwrap();
        assert_eq!(tab.url, "https://www.example.com/redirected");
        assert!(!tab.loading);
    }

    #[test]
    fn returning_to_new_tab_restores_its_state() {
        let mut store = TabStore::new();
        let id = store.open_new_tab(None);
        assert!(!store.restore_new_tab(id));

        store.navigate(id, "https://example.com/");
        store.set_title(id, "Example Domain");
        store.load_finished(id, "https://example.com/");
        assert!(store.restore_new_tab(id));
        let tab = store.get(id).unwrap();
        assert!(tab.is_new_tab);
        assert_eq!(tab.url, "");
        assert_eq!(tab.title, NEW_TAB_TITLE);
        assert!(!tab.loading);
        assert!(!store.restore_new_tab(id));

        assert!(!store.restore_new_tab(999));
    }

    #[test]
    fn forward_from_restored_new_tab_works_again() {
        let mut store = TabStore::new();
        let id = store.open_new_tab(None);
        store.navigate(id, "https://example.com/");
        store.load_finished(id, "https://example.com/");
        store.restore_new_tab(id);
        assert!(store.navigate(id, "https://example.com/"));
        let tab = store.get(id).unwrap();
        assert!(!tab.is_new_tab);
        assert_eq!(tab.url, "https://example.com/");
        assert_eq!(tab.title, "example.com");
    }

    #[test]
    fn non_web_urls_are_ignored() {
        let mut store = TabStore::new();
        let id = store.open_new_tab(None);
        assert!(!store.navigate(id, "about:blank"));
        assert!(!store.navigate(id, "data:text/html,x"));
        let tab = store.get(id).unwrap();
        assert!(tab.is_new_tab);
        assert_eq!(tab.url, "");
    }

    #[test]
    fn title_updates_ignore_blank_and_trim() {
        let mut store = TabStore::new();
        let id = store.open_new_tab(Some("https://example.com"));
        assert!(!store.set_title(id, "   "));
        assert!(store.set_title(id, "  Пример  "));
        assert_eq!(store.get(id).unwrap().title, "Пример");
        assert!(!store.set_title(id, "Пример"));
        assert!(store.set_title(id, "Другой заголовок"));
    }

    #[test]
    fn navigating_away_keeps_real_title() {
        let mut store = TabStore::new();
        let id = store.open_new_tab(Some("https://example.com"));
        store.set_title(id, "Example Domain");
        store.load_finished(id, "https://example.com");
        assert!(store.navigate(id, "https://example.org/next"));
        assert_eq!(store.get(id).unwrap().title, "Example Domain");
    }

    #[test]
    fn host_label_strips_www_and_handles_garbage() {
        assert_eq!(host_label("https://www.example.com/a"), "example.com");
        assert_eq!(host_label("https://sub.example.com/"), "sub.example.com");
        assert_eq!(host_label("not a url"), NEW_TAB_TITLE);
    }

    #[test]
    fn zoom_is_per_tab_and_validated() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        assert_eq!(store.get(a).unwrap().zoom, 1.0);
        assert!(store.set_zoom(a, 1.25));
        assert_eq!(store.get(a).unwrap().zoom, 1.25);
        assert!(!store.set_zoom(a, 1.25));
        assert!(!store.set_zoom(a, f64::NAN));
        assert!(!store.set_zoom(a, 0.0));
        assert!(!store.set_zoom(a, -1.0));
        assert!(!store.set_zoom(999, 1.5));
        assert_eq!(store.get(a).unwrap().zoom, 1.25);

        let b = store.open_new_tab(None);
        assert_eq!(store.get(b).unwrap().zoom, 1.0);
        assert_eq!(store.get(a).unwrap().zoom, 1.25);
    }

    #[test]
    fn open_with_zoom_applies_valid_zoom_only() {
        let mut store = TabStore::new();
        let a = store.open_with_zoom(Some("https://example.com"), 1.5);
        assert_eq!(store.get(a).unwrap().zoom, 1.5);
        let b = store.open_with_zoom(None, 2.0);
        assert_eq!(store.get(b).unwrap().zoom, 1.0);
        let c = store.open_with_zoom(Some("https://example.org"), f64::NAN);
        assert_eq!(store.get(c).unwrap().zoom, 1.0);
    }

    #[test]
    fn closed_web_tabs_are_remembered_for_reopen() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(Some("https://example.com/"));
        store.set_zoom(a, 1.25);
        let b = store.open_new_tab(Some("https://rust-lang.org/"));
        store.close(b);
        store.close(a);
        assert!(store.tabs().is_empty() || store.tabs().iter().all(|t| t.is_new_tab));

        let last = store.take_closed().expect("последняя закрытая");
        assert_eq!(last.url, "https://example.com/");
        assert_eq!(last.zoom, 1.25);
        let prev = store.take_closed().expect("предыдущая закрытая");
        assert_eq!(prev.url, "https://rust-lang.org/");
        assert_eq!(prev.zoom, 1.0);
        assert_eq!(store.take_closed(), None);
    }

    #[test]
    fn closing_new_tab_is_not_remembered() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(None);
        store.close(a);
        assert_eq!(store.take_closed(), None);
    }

    #[test]
    fn closed_stack_is_limited() {
        let mut store = TabStore::new();
        for index in 0..(MAX_CLOSED_TABS + 5) {
            let id = store.open_new_tab(Some(&format!("https://site{index}.example/")));
            store.close(id);
        }
        let mut count = 0;
        let mut first = None;
        while let Some(tab) = store.take_closed() {
            if count == 0 {
                first = Some(tab.url);
            }
            count += 1;
        }
        assert_eq!(count, MAX_CLOSED_TABS);
        assert_eq!(
            first.as_deref(),
            Some(format!("https://site{}.example/", MAX_CLOSED_TABS + 4).as_str())
        );
    }

    #[test]
    fn close_others_keeps_only_requested_tab() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(Some("https://a.example/"));
        let b = store.open_new_tab(Some("https://b.example/"));
        let c = store.open_new_tab(Some("https://c.example/"));
        let removed = store.close_others(b);
        assert_eq!(removed, vec![a, c]);
        assert_eq!(
            store.tabs().iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![b]
        );
        assert_eq!(store.active_id(), Some(b));
        // Закрытые «другие» вкладки можно вернуть по одной.
        assert_eq!(
            store.take_closed().map(|t| t.url),
            Some("https://c.example/".to_string())
        );
        assert_eq!(
            store.take_closed().map(|t| t.url),
            Some("https://a.example/".to_string())
        );
        assert!(store.close_others(999).is_empty());
        assert_eq!(store.active_id(), Some(b));
    }

    #[test]
    fn discard_removes_tab_without_replacement() {
        let mut store = TabStore::new();
        let a = store.open_new_tab(Some("https://a.example/"));
        let b = store.open_new_tab(Some("https://b.example/"));
        store.discard(b);
        assert!(store.get(b).is_none());
        assert_eq!(store.active_id(), Some(a));
        assert_eq!(store.tabs().len(), 1);
        store.discard(a);
        assert!(store.tabs().is_empty());
        assert_eq!(store.active_id(), None);
        store.discard(999);
    }
}
