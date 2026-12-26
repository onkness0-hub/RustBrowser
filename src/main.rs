// SPDX-License-Identifier: MIT

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! RustBrowser — лёгкий браузер на Rust.
//!
//! Окно создаётся через `tao`, содержимое — через `wry` (на Windows это WebView2).
//! Собственный интерфейс браузера (вкладки, адресная строка, кнопки окна) — это
//! отдельный «служебный» WebView с локальным HTML; каждая вкладка — свой WebView
//! поверх области контента. Обмен сообщениями идёт через IPC (`window.ipc`).

mod bookmarks;
mod dialog;
mod downloads;
mod history;
mod icon;
mod menu;
mod plugins;
mod session;
mod storage;
mod tabs;
mod theme;
mod url;
mod zoom;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Fullscreen, Window, WindowBuilder};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

use bookmarks::{Bookmark, Bookmarks};
use downloads::{DownloadItem, Downloads};
use history::{History, HistoryEntry};
use menu::TabMenuAction;
use plugins::Plugin;
use session::{Session, SessionTab};
use tabs::{CloseOutcome, NEW_TAB_TITLE, TabStore};
use theme::Theme;
use url::{SearchEngine, is_web_url, resolve_input};

/// Высота панели браузера (полоса вкладок 40 + панель навигации 44).
const CHROME_HEIGHT: f64 = 84.0;

const CHROME_BODY: &str = include_str!("../assets/chrome.html");
const CHROME_CSS: &str = include_str!("../assets/chrome.css");
const CHROME_JS: &str = include_str!("../assets/chrome.js");
const NEWTAB_HTML: &str = include_str!("../assets/newtab.html");
const PLUGINS_HTML: &str = include_str!("../assets/plugins.html");
const LIBRARY_HTML: &str = include_str!("../assets/library.html");
const DOWNLOADS_HTML: &str = include_str!("../assets/downloads.html");
/// Скрипт, внедряемый в каждую веб-страницу: горячие клавиши браузера.
const CONTENT_KEYS_JS: &str = include_str!("../assets/content.js");

fn chrome_html() -> String {
    format!(
        "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\">\
         <title>RustBrowser</title><style>{CHROME_CSS}</style></head>\
         <body>{CHROME_BODY}<script>{CHROME_JS}</script></body></html>"
    )
}

/// HTML стартовой страницы с применённой поисковой системой и темой.
fn newtab_html(engine: SearchEngine, light: bool) -> String {
    // Тема подставляется прямо в атрибут `<html>`, чтобы страница не мигала
    // тёмным фоном до выполнения скрипта.
    let html = NEWTAB_HTML.replacen(
        "<html lang=\"ru\" data-engine=\"google\">",
        &format!(
            "<html lang=\"ru\" data-engine=\"google\" data-theme=\"{}\">",
            if light { "light" } else { "dark" }
        ),
        1,
    );
    format!(
        "{html}\n<script>window.__rustBrowserSetSearch && window.__rustBrowserSetSearch(\"{}\");window.__rustBrowserSetTheme && window.__rustBrowserSetTheme({light});</script>",
        engine.id()
    )
}

/// Скрипт, который переключает поисковую систему на уже открытой стартовой странице.
fn search_engine_script(engine: SearchEngine) -> String {
    format!(
        "window.__rustBrowserSetSearch && window.__rustBrowserSetSearch(\"{}\")",
        engine.id()
    )
}

/// Скрипт, который переключает тему на уже открытой странице (панель, стартовая
/// страница, оверлеи). Обычные сайты этот объект игнорируют.
fn theme_script(light: bool) -> String {
    format!("window.__rustBrowserSetTheme && window.__rustBrowserSetTheme({light})")
}

/// Время в секундах Unix для истории и закладок.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Откуда пришла команда: из панели браузера, со страницы, из менеджера
/// плагинов или из библиотеки (закладки и история).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Chrome,
    Content(u64),
    Plugins,
    Library,
    Downloads,
}

/// Команды из JavaScript (`window.ipc.postMessage(JSON.stringify(...))`).
#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Cmd {
    /// Панель браузера загрузилась и готова принимать состояние.
    Ready,
    /// Менеджер плагинов загрузился и готов принимать состояние.
    PluginsReady,
    Navigate {
        input: String,
    },
    Back,
    Forward,
    Reload,
    NewTab {
        url: Option<String>,
    },
    CloseTab {
        id: Option<u64>,
    },
    ActivateTab {
        id: u64,
    },
    NextTab,
    PrevTab,
    SelectTab {
        index: usize,
    },
    SelectLast,
    FocusAddress,
    SettingsClosed,
    SetSearchEngine {
        engine: SearchEngine,
    },
    OpenPlugins,
    ClosePlugins,
    InstallPluginZip,
    InstallPluginFolder,
    SetPluginEnabled {
        id: String,
        enabled: bool,
    },
    RemovePlugin {
        id: String,
    },
    OpenPluginsDir,
    ReloadPlugins,
    CreateSamplePlugin,
    ToggleFullscreen,
    Zoom {
        delta: i32,
    },
    ResetZoom,
    Window {
        action: WindowAction,
    },
    #[serde(rename = "devtools")]
    DevTools,
    // ----- закладки, история и библиотека (v1.1) -----
    ToggleBookmark,
    OpenLibrary {
        tab: Option<LibraryTab>,
    },
    CloseLibrary,
    LibraryReady,
    SetLibraryTab {
        tab: LibraryTab,
    },
    RemoveBookmark {
        id: u64,
    },
    RemoveHistory {
        id: u64,
    },
    ClearHistory,
    OpenUrl {
        url: String,
        new_tab: Option<bool>,
    },
    // ----- вкладки и тема (v1.1) -----
    ReopenTab,
    DuplicateTab {
        id: u64,
    },
    ReloadTab {
        id: u64,
    },
    CloseOtherTabs {
        id: u64,
    },
    TabMenu {
        id: u64,
    },
    SetTheme {
        theme: Theme,
    },
    // ----- менеджер загрузок -----
    DownloadsReady,
    DownloadsOpen,
    DownloadsClose,
    DownloadsClearDone,
    DownloadsOpenFolder {
        id: u64,
    },
}

/// Раздел библиотеки: закладки или история.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LibraryTab {
    #[default]
    History,
    Bookmarks,
}

/// Что открыто поверх страниц: менеджер плагинов или библиотека.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayKind {
    Plugins,
    Library,
    Downloads,
}

/// Оверлей поверх области содержимого (отдельный WebView).
struct Overlay {
    kind: OverlayKind,
    view: WebView,
    ready: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum WindowAction {
    Minimize,
    Maximize,
    ToggleMaximize,
    Close,
    Drag,
}

/// События, которые обработчики WebView шлют в главный цикл событий.
enum UserEvent {
    Ipc {
        source: Source,
        body: String,
    },
    NavStarted {
        tab: u64,
        url: String,
    },
    TitleChanged {
        tab: u64,
        title: String,
    },
    PageLoad {
        tab: u64,
        event: PageLoadEvent,
        url: String,
    },
    NewWindow {
        url: String,
    },
    DownloadStarted {
        id: u64,
        url: String,
        path: String,
        received: u64,
        total: Option<u64>,
    },
    DownloadProgress {
        id: u64,
        received: u64,
        total: Option<u64>,
    },
    DownloadFinished {
        id: u64,
        received: u64,
        total: Option<u64>,
        path: Option<String>,
        status: &'static str,
    },
    /// Проверка через таймер: не зависла ли повторная попытка загрузки.
    DownloadStalled {
        id: u64,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TabSnapshot {
    id: u64,
    title: String,
    url: String,
    is_new_tab: bool,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateSnapshot {
    #[serde(rename = "type")]
    kind: &'static str,
    active: Option<u64>,
    tabs: Vec<TabSnapshot>,
    maximized: bool,
    fullscreen: bool,
    search_engine: SearchEngine,
    zoom: f64,
    plugins_active: usize,
    plugins_total: usize,
    plugins_open: bool,
    library_open: bool,
    downloads_open: bool,
    bookmarked: bool,
    theme: Theme,
    light: bool,
}

/// Уведомление в менеджере плагинов (успех или ошибка последнего действия).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PluginNotice {
    kind: &'static str,
    text: String,
    nonce: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PluginsSnapshot<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    plugins: &'a [Plugin],
    dir: String,
    notice: Option<&'a PluginNotice>,
}

/// Снимок библиотеки (закладки и история) для её оверлея.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibrarySnapshot<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    tab: LibraryTab,
    bookmarks: &'a [Bookmark],
    history: &'a [HistoryEntry],
    light: bool,
}

/// Снимок списка загрузок для его оверлея.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadsSnapshot<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    items: &'a [DownloadItem],
    light: bool,
}

/// Настройки браузера, которые сохраняются в `%LOCALAPPDATA%\RustBrowser\settings.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Settings {
    search_engine: SearchEngine,
    /// Включённость плагинов по id (переопределяет `enabled` из plugin.json).
    plugin_states: HashMap<String, bool>,
    /// Тема оформления: тёмная, светлая или как в системе.
    theme: Theme,
}

struct Browser {
    window: Window,
    context: WebContext,
    proxy: EventLoopProxy<UserEvent>,
    chrome: Option<WebView>,
    chrome_ready: bool,
    store: TabStore,
    views: HashMap<u64, WebView>,
    /// Логический размер внутренней области окна.
    size: (f64, f64),
    maximized: bool,
    fullscreen: bool,
    settings: Settings,
    /// Каталог данных пользователя (`%LOCALAPPDATA%\RustBrowser`).
    data_dir: PathBuf,
    bookmark_store: Bookmarks,
    history_store: History,
    downloads: Downloads,
    /// Счётчик id для новых загрузок (продолжает `downloads.next_id`).
    download_ids: Arc<AtomicU64>,
    /// Раздел, открытый в библиотеке (закладки или история).
    library_tab: LibraryTab,
    plugins_dir: PathBuf,
    plugins: Vec<Plugin>,
    overlay: Option<Overlay>,
    plugin_notice: Option<PluginNotice>,
    plugin_notice_seq: u64,
}

impl Browser {
    #[allow(clippy::too_many_arguments)]
    fn new(
        window: Window,
        context: WebContext,
        proxy: EventLoopProxy<UserEvent>,
        chrome: WebView,
        size: (f64, f64),
        settings: Settings,
        data_dir: PathBuf,
        plugins: Vec<Plugin>,
    ) -> Self {
        let maximized = window.is_maximized();
        let bookmark_store = Bookmarks::load(&data_dir.join("bookmarks.json"));
        let history_store = History::load(&data_dir.join("history.json"));
        let downloads = Downloads::load(&data_dir.join("downloads.json"));
        let download_ids = Arc::new(AtomicU64::new(downloads.next_id()));
        let plugins_dir = data_dir.join("plugins");
        Self {
            window,
            context,
            proxy,
            chrome: Some(chrome),
            chrome_ready: false,
            store: TabStore::new(),
            views: HashMap::new(),
            size,
            maximized,
            fullscreen: false,
            settings,
            data_dir,
            bookmark_store,
            history_store,
            downloads,
            download_ids,
            library_tab: LibraryTab::default(),
            plugins_dir,
            plugins,
            overlay: None,
            plugin_notice: None,
            plugin_notice_seq: 0,
        }
    }

    fn bookmarks_path(&self) -> PathBuf {
        self.data_dir.join("bookmarks.json")
    }

    fn history_path(&self) -> PathBuf {
        self.data_dir.join("history.json")
    }

    fn session_path(&self) -> PathBuf {
        self.data_dir.join("session.json")
    }

    fn downloads_path(&self) -> PathBuf {
        self.data_dir.join("downloads.json")
    }

    fn save_bookmarks(&self) {
        self.bookmark_store.save(&self.bookmarks_path());
    }

    fn save_history(&self) {
        self.history_store.save(&self.history_path());
    }

    fn save_downloads(&self) {
        self.downloads.save(&self.downloads_path());
    }

    fn session_snapshot(&self) -> Session {
        let tabs = self
            .store
            .tabs()
            .iter()
            .map(
                |tab| match (!tab.is_new_tab && is_web_url(&tab.url)).then(|| tab.url.clone()) {
                    Some(url) => SessionTab::web(&url, tab.zoom),
                    None => SessionTab::blank(),
                },
            )
            .collect();
        let active = self
            .store
            .active_id()
            .and_then(|id| self.store.tabs().iter().position(|tab| tab.id == id))
            .unwrap_or(0);
        Session { tabs, active }
    }

    /// Сохраняет текущий набор вкладок для восстановления при следующем запуске.
    fn save_session(&self) {
        self.session_snapshot().save(&self.session_path());
    }

    fn chrome_bounds(size: (f64, f64)) -> Rect {
        Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(size.0.max(0.0), CHROME_HEIGHT).into(),
        }
    }

    fn content_bounds(&self) -> Rect {
        let (w, h) = self.size;
        if self.fullscreen {
            Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(w.max(0.0), h.max(0.0)).into(),
            }
        } else {
            Rect {
                position: LogicalPosition::new(0.0, CHROME_HEIGHT).into(),
                size: LogicalSize::new(w.max(0.0), (h - CHROME_HEIGHT).max(0.0)).into(),
            }
        }
    }

    /// Применяет текущий режим окна (обычный или полноэкранный) ко всем WebView.
    fn apply_layout(&self) {
        if let Some(chrome) = &self.chrome {
            if self.fullscreen {
                let _ = chrome.set_visible(false);
            } else {
                let _ = chrome.set_bounds(Self::chrome_bounds(self.size));
                let _ = chrome.set_visible(true);
            }
        }
        self.sync_active_view();
    }

    // ----- создание представлений -----

    fn create_content_view(
        &mut self,
        id: u64,
        url: Option<String>,
        visible: bool,
    ) -> wry::Result<WebView> {
        let bounds = self.content_bounds();
        let light = self.settings.theme.is_light();
        let initial_engine = self.settings.search_engine;
        let mut init_script = plugins::build_init_script(CONTENT_KEYS_JS, &self.plugins);
        if url.is_none() {
            // Стартовая страница читает тему сразу при отрисовке, без мигания.
            init_script.push_str(&format!(
                "\nwindow.__rbTheme = '{}';",
                if light { "light" } else { "dark" }
            ));
        }
        let zoom_level = self.store.get(id).map(|tab| tab.zoom).unwrap_or(1.0);
        let proxy_ipc = self.proxy.clone();
        let proxy_nav = self.proxy.clone();
        let proxy_title = self.proxy.clone();
        let proxy_load = self.proxy.clone();
        let proxy_new = self.proxy.clone();

        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_bounds(bounds)
            .with_visible(visible)
            .with_background_color((255, 255, 255, 255))
            .with_initialization_script(init_script)
            // Масштаб меняем сами через Ctrl+ / Ctrl- / Ctrl+0, чтобы значение
            // в хранилище вкладок всегда совпадало с реальным масштабом WebView.
            .with_hotkeys_zoom(false)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let _ = proxy_ipc.send_event(UserEvent::Ipc {
                    source: Source::Content(id),
                    body: req.body().clone(),
                });
            })
            .with_navigation_handler(move |url: String| {
                let _ = proxy_nav.send_event(UserEvent::NavStarted { tab: id, url });
                true
            })
            .with_document_title_changed_handler(move |title: String| {
                let _ = proxy_title.send_event(UserEvent::TitleChanged { tab: id, title });
            })
            .with_on_page_load_handler(move |event, url| {
                let _ = proxy_load.send_event(UserEvent::PageLoad {
                    tab: id,
                    event,
                    url,
                });
            })
            .with_new_window_req_handler(move |url, _features| {
                let _ = proxy_new.send_event(UserEvent::NewWindow { url });
                NewWindowResponse::Deny
            })
            .with_devtools(true);

        let view = match url {
            Some(url) => builder.with_url(url).build_as_child(&self.window)?,
            None => builder
                .with_html(newtab_html(initial_engine, light))
                .build_as_child(&self.window)?,
        };
        let _ = view.zoom(zoom_level);
        #[cfg(windows)]
        if let Err(err) =
            attach_download_handlers(&view, self.proxy.clone(), Arc::clone(&self.download_ids))
        {
            eprintln!("RustBrowser: не удалось подписаться на загрузки: {err}");
        }
        Ok(view)
    }

    /// Показывает WebView активной вкладки и прячет остальные.
    /// Если открыт оверлей (плагины или библиотека), все вкладки скрыты под ним.
    fn sync_active_view(&self) {
        let active = self.store.active_id();
        let bounds = self.content_bounds();
        let overlay_open = self.overlay.is_some();
        for (id, view) in &self.views {
            if Some(*id) == active {
                let _ = view.set_bounds(bounds);
                let _ = view.set_visible(!overlay_open);
            } else {
                let _ = view.set_visible(false);
            }
        }
        if let Some(overlay) = &self.overlay {
            let _ = overlay.view.set_bounds(bounds);
            let _ = overlay.view.set_visible(true);
        }
    }

    fn focus_active_content(&self) {
        if let Some(id) = self.store.active_id()
            && let Some(view) = self.views.get(&id)
        {
            let _ = view.focus();
        }
    }

    fn focus_address_bar(&self) {
        if let Some(chrome) = &self.chrome {
            let _ = chrome.focus();
            let _ = chrome.evaluate_script(
                "window.__rustBrowserFocusAddress && window.__rustBrowserFocusAddress()",
            );
        }
    }

    /// Фокус на то, что сейчас видно пользователю: оверлей (плагины или
    /// библиотека), адресная строка новой вкладки или содержимое активной вкладки.
    fn focus_active_page(&self) {
        if let Some(overlay) = &self.overlay {
            let _ = overlay.view.focus();
            return;
        }
        if !self.fullscreen && self.store.active().is_some_and(|tab| tab.is_new_tab) {
            self.focus_address_bar();
        } else {
            // В полноэкранном режиме панель браузера скрыта: фокус всегда
            // остаётся на странице, иначе клавиши (включая F11) теряются.
            self.focus_active_content();
        }
    }

    /// Переключает поисковую систему на уже открытых стартовых страницах.
    fn apply_search_engine(&self) {
        let script = search_engine_script(self.settings.search_engine);
        for view in self.views.values() {
            let _ = view.evaluate_script(&script);
        }
    }

    fn apply_search_engine_to_tab(&self, tab: u64) {
        if let Some(view) = self.views.get(&tab) {
            let _ = view.evaluate_script(&search_engine_script(self.settings.search_engine));
        }
    }

    /// Переключает тему на уже открытых страницах и оверлее.
    fn apply_theme(&self) {
        let script = theme_script(self.settings.theme.is_light());
        for view in self.views.values() {
            let _ = view.evaluate_script(&script);
        }
        if let Some(overlay) = &self.overlay {
            let _ = overlay.view.evaluate_script(&script);
        }
    }

    fn open_new_tab(&mut self, url: Option<String>) {
        self.open_tab_with_zoom(url, 1.0);
    }

    /// Открывает новую вкладку (возможно, с сохранённым масштабом) и делает её активной.
    fn open_tab_with_zoom(&mut self, url: Option<String>, zoom: f64) {
        self.dismiss_overlay();
        let id = self.store.open_with_zoom(url.as_deref(), zoom);
        match self.create_content_view(id, url, true) {
            Ok(view) => {
                self.views.insert(id, view);
            }
            Err(err) => {
                eprintln!("RustBrowser: не удалось создать вкладку: {err}");
                self.store.discard(id);
                return;
            }
        }
        self.sync_active_view();
        self.focus_active_page();
        self.push_state();
        self.save_session();
    }

    fn close_tab(&mut self, id: u64) {
        match self.store.close(id) {
            CloseOutcome::NotFound => {}
            CloseOutcome::Closed { new_active: _ } => {
                self.views.remove(&id);
                self.sync_active_view();
                if self.overlay.is_none() {
                    self.focus_active_page();
                }
                self.push_state();
                self.save_session();
            }
            CloseOutcome::ReplacedWithNew { new_tab } => {
                self.views.remove(&id);
                match self.create_content_view(new_tab, None, true) {
                    Ok(view) => {
                        self.views.insert(new_tab, view);
                    }
                    Err(err) => eprintln!("RustBrowser: не удалось создать вкладку: {err}"),
                }
                self.sync_active_view();
                self.focus_active_page();
                self.push_state();
                self.save_session();
            }
        }
    }

    /// Дублирует вкладку: та же страница (или пустая новая) и тот же масштаб.
    fn duplicate_tab(&mut self, id: u64) {
        let Some(tab) = self.store.get(id) else {
            return;
        };
        let (url, zoom) = if tab.is_new_tab || tab.url.is_empty() {
            (None, 1.0)
        } else {
            (Some(tab.url.clone()), tab.zoom)
        };
        self.open_tab_with_zoom(url, zoom);
    }

    /// Ctrl+Shift+T: возвращает последнюю закрытую веб-вкладку.
    fn reopen_closed_tab(&mut self) {
        self.dismiss_overlay();
        let Some(closed) = self.store.take_closed() else {
            return;
        };
        self.open_tab_with_zoom(Some(closed.url), closed.zoom);
    }

    /// Закрывает все вкладки, кроме указанной, и делает её активной.
    fn close_other_tabs(&mut self, id: u64) {
        self.dismiss_overlay();
        if self.store.get(id).is_none() {
            return;
        }
        if self.store.active_id() != Some(id) {
            self.store.activate(id);
            self.sync_active_view();
        }
        let removed = self.store.close_others(id);
        for removed_id in removed {
            self.views.remove(&removed_id);
        }
        self.focus_active_content();
        self.push_state();
        self.save_session();
    }

    /// Восстанавливает вкладки прошлого сеанса. Если восстанавливать нечего
    /// или ничего не удалось создать — открывает одну новую вкладку.
    fn restore_session(&mut self, session: &Session) {
        if !session.has_content() {
            self.open_new_tab(None);
            return;
        }
        let mut restored: Vec<(usize, u64)> = Vec::new();
        for (index, tab) in session
            .tabs
            .iter()
            .take(session::MAX_SESSION_TABS)
            .enumerate()
        {
            let url = tab
                .url
                .as_deref()
                .filter(|url| is_web_url(url))
                .map(str::to_string);
            let zoom = if url.is_some() { tab.zoom } else { 1.0 };
            let id = self.store.open_with_zoom(url.as_deref(), zoom);
            match self.create_content_view(id, url, false) {
                Ok(view) => {
                    self.views.insert(id, view);
                    restored.push((index, id));
                }
                Err(err) => {
                    eprintln!("RustBrowser: не удалось восстановить вкладку: {err}");
                    self.store.discard(id);
                }
            }
        }
        let Some(&(_, target)) = restored
            .iter()
            .min_by_key(|(index, _)| index.abs_diff(session.active))
        else {
            self.open_new_tab(None);
            return;
        };
        self.store.activate(target);
        self.sync_active_view();
        self.focus_active_page();
        self.push_state();
        self.save_session();
    }

    // ----- оверлеи: менеджер плагинов и библиотека -----

    /// Создаёт WebView оверлея поверх области содержимого.
    fn build_overlay(&mut self, kind: OverlayKind, html: String) -> wry::Result<Overlay> {
        let proxy_ipc = self.proxy.clone();
        let bounds = self.content_bounds();
        let light = self.settings.theme.is_light();
        let source = match kind {
            OverlayKind::Plugins => Source::Plugins,
            OverlayKind::Library => Source::Library,
            OverlayKind::Downloads => Source::Downloads,
        };
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_html(html)
            .with_initialization_script(format!(
                "window.__rbTheme = '{}';",
                if light { "light" } else { "dark" }
            ))
            .with_bounds(bounds)
            .with_visible(true)
            .with_background_color(if light {
                (245, 247, 250, 255)
            } else {
                (20, 23, 29, 255)
            })
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let _ = proxy_ipc.send_event(UserEvent::Ipc {
                    source,
                    body: req.body().clone(),
                });
            });
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder
                .with_default_context_menus(false)
                .with_browser_accelerator_keys(false)
        };
        let view = builder.build_as_child(&self.window)?;
        Ok(Overlay {
            kind,
            view,
            ready: false,
        })
    }

    fn open_plugins_overlay(&mut self) {
        if let Some(overlay) = &self.overlay
            && overlay.kind == OverlayKind::Plugins
        {
            self.focus_active_page();
            return;
        }
        match self.build_overlay(OverlayKind::Plugins, PLUGINS_HTML.to_string()) {
            Ok(overlay) => {
                self.overlay = Some(overlay);
                self.plugin_notice = None;
                self.sync_active_view();
                self.push_state();
            }
            Err(err) => {
                eprintln!("RustBrowser: не удалось открыть менеджер плагинов: {err}");
            }
        }
    }

    fn open_library_overlay(&mut self, tab: Option<LibraryTab>) {
        if let Some(tab) = tab {
            self.library_tab = tab;
        }
        if let Some(overlay) = &self.overlay
            && overlay.kind == OverlayKind::Library
        {
            let _ = overlay.view.focus();
            self.push_library_state();
            return;
        }
        match self.build_overlay(OverlayKind::Library, LIBRARY_HTML.to_string()) {
            Ok(overlay) => {
                self.overlay = Some(overlay);
                self.sync_active_view();
                self.push_state();
            }
            Err(err) => {
                eprintln!("RustBrowser: не удалось открыть библиотеку: {err}");
            }
        }
    }

    fn open_downloads_overlay(&mut self) {
        if let Some(overlay) = &self.overlay
            && overlay.kind == OverlayKind::Downloads
        {
            let _ = overlay.view.focus();
            self.push_downloads_state();
            return;
        }
        match self.build_overlay(OverlayKind::Downloads, DOWNLOADS_HTML.to_string()) {
            Ok(overlay) => {
                self.overlay = Some(overlay);
                self.sync_active_view();
                self.push_state();
            }
            Err(err) => {
                eprintln!("RustBrowser: не удалось открыть менеджер загрузок: {err}");
            }
        }
    }

    /// Закрывает оверлей, возвращая активную вкладку на экран.
    /// Новое состояние панели отправляется, только если оверлей был открыт.
    fn dismiss_overlay(&mut self) -> Option<OverlayKind> {
        let overlay = self.overlay.take()?;
        if overlay.kind == OverlayKind::Plugins {
            self.plugin_notice = None;
        }
        self.sync_active_view();
        self.push_state();
        Some(overlay.kind)
    }

    fn close_overlay(&mut self) {
        if self.dismiss_overlay().is_some() {
            self.focus_active_page();
        }
    }

    fn set_plugin_notice(&mut self, kind: &'static str, text: impl Into<String>) {
        self.plugin_notice_seq += 1;
        self.plugin_notice = Some(PluginNotice {
            kind,
            text: text.into(),
            nonce: self.plugin_notice_seq,
        });
    }

    fn plugin_overrides(&self) -> HashMap<String, bool> {
        self.settings
            .plugin_states
            .iter()
            .map(|(id, enabled)| (id.clone(), *enabled))
            .collect()
    }

    fn reload_plugins(&mut self) {
        self.plugins = plugins::load_plugins(&self.plugins_dir, &self.plugin_overrides());
    }

    /// Пересоздаёт WebView всех вкладок, чтобы новые плагины (или их отключение)
    /// применились к уже открытым страницам.
    fn rebuild_content_views(&mut self) {
        self.views.clear();
        let tabs: Vec<(u64, Option<String>)> = self
            .store
            .tabs()
            .iter()
            .map(|tab| {
                if tab.is_new_tab || tab.url.is_empty() {
                    (tab.id, None)
                } else {
                    (tab.id, Some(tab.url.clone()))
                }
            })
            .collect();
        for (id, url) in tabs {
            match self.create_content_view(id, url, false) {
                Ok(view) => {
                    self.views.insert(id, view);
                }
                Err(err) => {
                    eprintln!("RustBrowser: не удалось пересоздать вкладку {id}: {err}");
                }
            }
        }
        self.sync_active_view();
        if self.overlay.is_none() {
            self.focus_active_page();
        }
    }

    fn after_plugins_changed(&mut self) {
        self.reload_plugins();
        self.rebuild_content_views();
        self.push_state();
        self.push_plugins_state();
        // Пересоздание WebView забирает фокус; возвращаем его оверлею (если он
        // открыт) или видимой странице, чтобы клавиши вроде Esc продолжали работать.
        self.focus_active_page();
    }

    fn install_plugin_zip(&mut self, archive: &Path) {
        let temp = std::env::temp_dir().join(format!("rustbrowser-plugin-{}", unique_suffix()));
        let result = (|| -> Result<Plugin, String> {
            std::fs::create_dir_all(&temp)
                .map_err(|err| format!("не удалось создать временную папку: {err}"))?;
            plugins::extract_zip(archive, &temp)?;
            plugins::install_from_dir(&temp, &self.plugins_dir, &self.plugin_overrides())
        })();
        let _ = std::fs::remove_dir_all(&temp);
        match result {
            Ok(plugin) => {
                self.set_plugin_notice(
                    "ok",
                    format!(
                        "Плагин «{}» установлен. Вкладки перезагружены.",
                        plugin.name
                    ),
                );
                self.after_plugins_changed();
            }
            Err(err) => {
                self.set_plugin_notice("error", format!("Не удалось установить плагин: {err}"));
                self.push_plugins_state();
            }
        }
    }

    fn install_plugin_folder(&mut self, folder: &Path) {
        match plugins::install_from_dir(folder, &self.plugins_dir, &self.plugin_overrides()) {
            Ok(plugin) => {
                self.set_plugin_notice(
                    "ok",
                    format!(
                        "Плагин «{}» установлен. Вкладки перезагружены.",
                        plugin.name
                    ),
                );
                self.after_plugins_changed();
            }
            Err(err) => {
                self.set_plugin_notice("error", format!("Не удалось установить плагин: {err}"));
                self.push_plugins_state();
            }
        }
    }

    fn set_plugin_enabled(&mut self, id: &str, enabled: bool) {
        let Some(plugin) = self.plugins.iter().find(|plugin| plugin.id == id).cloned() else {
            return;
        };
        if let Some(error) = plugin.error {
            self.set_plugin_notice(
                "error",
                format!("Плагин «{}» не загрузился: {error}", plugin.name),
            );
            self.push_plugins_state();
            return;
        }
        if plugin.enabled == enabled {
            self.push_plugins_state();
            return;
        }
        self.settings.plugin_states.insert(id.to_string(), enabled);
        save_settings(&self.settings);
        self.set_plugin_notice(
            "ok",
            format!(
                "Плагин «{}» {}. Открытые вкладки перезагружены.",
                plugin.name,
                if enabled {
                    "включён"
                } else {
                    "выключен"
                }
            ),
        );
        self.after_plugins_changed();
    }

    fn remove_plugin(&mut self, id: &str) {
        let Some(plugin) = self.plugins.iter().find(|plugin| plugin.id == id).cloned() else {
            return;
        };
        match plugins::remove_plugin(&plugin.dir, &self.plugins_dir) {
            Ok(()) => {
                self.settings.plugin_states.remove(id);
                save_settings(&self.settings);
                self.set_plugin_notice(
                    "ok",
                    format!("Плагин «{}» удалён. Вкладки перезагружены.", plugin.name),
                );
                self.after_plugins_changed();
            }
            Err(err) => {
                self.set_plugin_notice("error", format!("Не удалось удалить плагин: {err}"));
                self.push_plugins_state();
            }
        }
    }

    fn reload_plugins_list(&mut self) {
        self.reload_plugins();
        self.set_plugin_notice("ok", "Список плагинов обновлён с диска.");
        self.after_plugins_changed();
    }

    fn create_sample_plugin(&mut self) {
        match plugins::create_sample_plugin(&self.plugins_dir) {
            Ok(_) => {
                self.set_plugin_notice(
                    "ok",
                    "Пример плагина «hello» создан и включён. Посмотрите на правый нижний угол страницы.",
                );
                self.after_plugins_changed();
            }
            Err(err) => {
                self.set_plugin_notice("error", err);
                self.push_plugins_state();
            }
        }
    }

    // ----- действия -----

    fn navigate_active(&mut self, url: &str) {
        let Some(id) = self.store.active_id() else {
            return;
        };
        let Some(view) = self.views.get(&id) else {
            return;
        };
        if let Err(err) = view.load_url(url) {
            eprintln!("RustBrowser: не удалось открыть {url}: {err}");
            return;
        }
        // Сразу показываем адрес и спиннер, не дожидаясь событий навигации.
        self.store.navigate(id, url);
        self.push_state();
        self.focus_active_content();
    }

    fn with_active_view(&self, f: impl FnOnce(&WebView)) {
        if let Some(id) = self.store.active_id()
            && let Some(view) = self.views.get(&id)
        {
            f(view);
        }
    }

    fn change_zoom(&mut self, delta: Option<i32>) {
        let Some((id, current)) = self.store.active().map(|tab| (tab.id, tab.zoom)) else {
            return;
        };
        let next = match delta {
            Some(delta) => zoom::step(current, delta),
            None => 1.0,
        };
        if (next - current).abs() <= f64::EPSILON {
            return;
        }
        self.store.set_zoom(id, next);
        if let Some(view) = self.views.get(&id) {
            let _ = view.zoom(next);
        }
        self.push_state();
        self.save_session();
    }

    /// Ctrl+D: добавляет текущую страницу в закладки или убирает из них.
    fn toggle_bookmark(&mut self) {
        let Some(tab) = self
            .store
            .active()
            .filter(|tab| !tab.is_new_tab && is_web_url(&tab.url))
            .cloned()
        else {
            return;
        };
        let title = if tab.title == NEW_TAB_TITLE {
            ""
        } else {
            tab.title.as_str()
        };
        self.bookmark_store.toggle(&tab.url, title, unix_now());
        self.save_bookmarks();
        self.push_state();
        self.push_library_state();
    }

    /// Показывает нативное контекстное меню вкладки и выполняет выбор.
    fn show_tab_menu(&mut self, id: u64) {
        if self.store.get(id).is_none() {
            return;
        }
        let Some(owner) = self.owner_hwnd() else {
            return;
        };
        let total = self.store.tabs().len();
        match menu::show_tab_menu(owner, total) {
            Some(TabMenuAction::Reload) => {
                if let Some(view) = self.views.get(&id) {
                    let _ = view.reload();
                }
                if self.store.active_id() == Some(id) && self.overlay.is_none() {
                    self.focus_active_content();
                }
            }
            Some(TabMenuAction::Duplicate) => self.duplicate_tab(id),
            Some(TabMenuAction::Close) => {
                self.close_tab(id);
                if self.overlay.is_none() {
                    self.focus_active_page();
                }
            }
            Some(TabMenuAction::CloseOthers) => self.close_other_tabs(id),
            None => {}
        }
    }

    fn toggle_fullscreen(&mut self) {
        let entering = self.window.fullscreen().is_none();
        if entering {
            self.dismiss_overlay();
        }
        if entering {
            self.window
                .set_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            self.window.set_fullscreen(None);
        }
        self.fullscreen = self.window.fullscreen().is_some();
        self.apply_layout();
        self.focus_active_page();
        self.push_state();
    }

    fn cycle_tab(&mut self, delta: i32) {
        if self.store.tabs().len() < 2 {
            return;
        }
        self.dismiss_overlay();
        if self.store.cycle(delta).is_some() {
            self.sync_active_view();
            self.focus_active_content();
            self.push_state();
            self.save_session();
        }
    }

    fn window_action(&mut self, action: WindowAction) {
        match action {
            WindowAction::Minimize => self.window.set_minimized(true),
            WindowAction::Maximize | WindowAction::ToggleMaximize => {
                if self.fullscreen {
                    return;
                }
                let next = !self.window.is_maximized();
                self.window.set_maximized(next);
                self.push_state();
            }
            WindowAction::Close => {}
            WindowAction::Drag => {
                if !self.fullscreen {
                    let _ = self.window.drag_window();
                }
            }
        }
    }

    // ----- обработка событий -----

    /// Возвращает `true`, если приложение должно завершиться.
    fn on_user_event(&mut self, event: UserEvent) -> bool {
        match event {
            UserEvent::Ipc { source, body } => {
                let Ok(cmd) = serde_json::from_str::<Cmd>(&body) else {
                    return false;
                };
                self.handle_cmd(source, cmd)
            }
            UserEvent::DownloadStarted {
                id,
                url,
                path,
                received,
                total,
            } => {
                // Повторная попытка WebView2 приходит как новая загрузка с тем
                // же адресом и путём, пока прошлая запись ещё не завершена.
                let retry = !path.is_empty()
                    && self.downloads.items().iter().any(|item| {
                        item.status != "done"
                            && item.url == url
                            && item.path.as_deref() == Some(path.as_str())
                    });
                if self.downloads.start(id, &url, Some(&path), received, total) {
                    self.save_downloads();
                    self.push_downloads_state();
                    if retry {
                        // Иногда последняя автоматическая попытка WebView2 так
                        // и не начинает получать байты и не присылает
                        // StateChanged. Если за 8 секунд прогресса нет — это
                        // ошибка загрузки.
                        let proxy = self.proxy.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_secs(8));
                            let _ = proxy.send_event(UserEvent::DownloadStalled { id });
                        });
                    }
                }
                false
            }
            UserEvent::DownloadStalled { id } => {
                let stalled = self
                    .downloads
                    .get(id)
                    .is_some_and(|item| item.status == "downloading" && item.received == 0);
                if stalled {
                    let total = self.downloads.get(id).and_then(|item| item.total);
                    if self.downloads.finish(id, 0, total, None, "error") {
                        self.save_downloads();
                        self.push_downloads_state();
                    }
                }
                false
            }
            UserEvent::DownloadProgress {
                id,
                received,
                total,
            } => {
                if self.downloads.update_progress(id, received, total) {
                    self.save_downloads();
                    self.push_downloads_state();
                }
                false
            }
            UserEvent::DownloadFinished {
                id,
                received,
                total,
                path,
                status,
            } => {
                if self
                    .downloads
                    .finish(id, received, total, path.as_deref(), status)
                {
                    self.save_downloads();
                    self.push_downloads_state();
                }
                false
            }
            UserEvent::NavStarted { tab, url } => {
                if self.store.navigate(tab, &url) {
                    self.push_state();
                    self.save_session();
                }
                false
            }
            UserEvent::TitleChanged { tab, title } => {
                if self.store.set_title(tab, &title) {
                    self.push_state();
                }
                // Заголовок обычно приходит после события загрузки — обновляем
                // им запись в истории (если она уже есть и это не новая вкладка).
                let url = self
                    .store
                    .get(tab)
                    .filter(|tab| !tab.is_new_tab && is_web_url(&tab.url))
                    .map(|tab| tab.url.clone());
                if let Some(url) = url
                    && self.history_store.update_title(&url, &title)
                {
                    self.save_history();
                    self.push_library_state();
                }
                false
            }
            UserEvent::PageLoad { tab, event, url } => {
                let mut history_changed = false;
                let changed = match event {
                    PageLoadEvent::Started => is_web_url(&url) && self.store.navigate(tab, &url),
                    // `about:blank` — это либо созданная через `with_html` стартовая
                    // страница, либо возврат на неё кнопкой «Назад».
                    PageLoadEvent::Finished if url == "about:blank" => {
                        self.apply_search_engine_to_tab(tab);
                        self.store.restore_new_tab(tab)
                    }
                    PageLoadEvent::Finished => {
                        let changed = self.store.load_finished(tab, &url);
                        if is_web_url(&url) {
                            let title = self
                                .store
                                .get(tab)
                                .map(|tab| tab.title.clone())
                                .unwrap_or_default();
                            history_changed = self.history_store.record(&url, &title, unix_now());
                        }
                        changed
                    }
                };
                if history_changed {
                    self.save_history();
                    self.push_library_state();
                }
                if changed {
                    self.push_state();
                    self.save_session();
                }
                false
            }
            UserEvent::NewWindow { url } => {
                if is_web_url(&url) {
                    self.open_new_tab(Some(url));
                }
                false
            }
        }
    }

    #[cfg(windows)]
    fn owner_hwnd(&self) -> Option<isize> {
        use tao::platform::windows::WindowExtWindows;
        Some(self.window.hwnd())
    }

    #[cfg(not(windows))]
    fn owner_hwnd(&self) -> Option<isize> {
        None
    }

    /// Возвращает `true`, если приложение должно завершиться.
    fn handle_cmd(&mut self, source: Source, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Ready => {
                self.chrome_ready = true;
                self.push_state();
                self.focus_active_page();
            }
            Cmd::PluginsReady => {
                let ready = self
                    .overlay
                    .as_mut()
                    .filter(|overlay| overlay.kind == OverlayKind::Plugins)
                    .map(|overlay| overlay.ready = true)
                    .is_some();
                if ready {
                    self.push_plugins_state();
                    self.focus_active_page();
                }
            }
            Cmd::LibraryReady => {
                let ready = self
                    .overlay
                    .as_mut()
                    .filter(|overlay| overlay.kind == OverlayKind::Library)
                    .map(|overlay| overlay.ready = true)
                    .is_some();
                if ready {
                    self.push_library_state();
                    self.focus_active_page();
                }
            }
            Cmd::DownloadsReady => {
                let ready = self
                    .overlay
                    .as_mut()
                    .filter(|overlay| overlay.kind == OverlayKind::Downloads)
                    .map(|overlay| overlay.ready = true)
                    .is_some();
                if ready {
                    self.push_downloads_state();
                    self.focus_active_page();
                }
            }
            Cmd::Navigate { input } => {
                self.dismiss_overlay();
                if let Some(target) = resolve_input(&input, self.settings.search_engine) {
                    self.navigate_active(&target);
                } else if source == Source::Chrome {
                    self.push_state();
                    self.focus_active_content();
                }
            }
            Cmd::Back => {
                self.dismiss_overlay();
                self.with_active_view(|view| {
                    let _ = view.go_back();
                });
                self.focus_active_content();
            }
            Cmd::Forward => {
                self.dismiss_overlay();
                self.with_active_view(|view| {
                    let _ = view.go_forward();
                });
                self.focus_active_content();
            }
            Cmd::Reload => {
                self.dismiss_overlay();
                self.with_active_view(|view| {
                    let _ = view.reload();
                });
                self.focus_active_content();
            }
            Cmd::NewTab { url } => {
                let target = url.and_then(|raw| resolve_input(&raw, self.settings.search_engine));
                self.open_new_tab(target);
            }
            Cmd::CloseTab { id } => {
                self.dismiss_overlay();
                let id = id.or_else(|| self.store.active_id());
                if let Some(id) = id {
                    self.close_tab(id);
                }
            }
            Cmd::ActivateTab { id } => {
                let had_overlay = self.overlay.is_some();
                self.dismiss_overlay();
                if self.store.activate(id) {
                    self.sync_active_view();
                    self.focus_active_content();
                    self.push_state();
                } else if had_overlay {
                    self.focus_active_content();
                }
            }
            Cmd::NextTab => self.cycle_tab(1),
            Cmd::PrevTab => self.cycle_tab(-1),
            Cmd::SelectTab { index } => {
                let had_overlay = self.overlay.is_some();
                self.dismiss_overlay();
                if self.store.select_index(index) {
                    self.sync_active_view();
                    self.focus_active_content();
                    self.push_state();
                } else if had_overlay {
                    self.focus_active_content();
                }
            }
            Cmd::SelectLast => {
                let had_overlay = self.overlay.is_some();
                self.dismiss_overlay();
                if self.store.select_last() {
                    self.sync_active_view();
                    self.focus_active_content();
                    self.push_state();
                } else if had_overlay {
                    self.focus_active_content();
                }
            }
            Cmd::FocusAddress => {
                if !self.fullscreen {
                    self.dismiss_overlay();
                    self.focus_address_bar();
                }
            }
            Cmd::SetSearchEngine { engine } => {
                if self.settings.search_engine != engine {
                    self.settings.search_engine = engine;
                    save_settings(&self.settings);
                    self.apply_search_engine();
                    self.push_state();
                }
            }
            Cmd::SettingsClosed => {
                self.focus_active_page();
            }
            Cmd::OpenPlugins => {
                self.open_plugins_overlay();
            }
            Cmd::ClosePlugins => {
                self.close_overlay();
            }
            Cmd::OpenLibrary { tab } => {
                self.open_library_overlay(tab);
            }
            Cmd::CloseLibrary => {
                self.close_overlay();
            }
            Cmd::SetLibraryTab { tab } => {
                if self.library_tab != tab {
                    self.library_tab = tab;
                    self.push_library_state();
                }
            }
            Cmd::ToggleBookmark => {
                self.toggle_bookmark();
            }
            Cmd::RemoveBookmark { id } => {
                if self.bookmark_store.remove(id) {
                    self.save_bookmarks();
                    self.push_state();
                    self.push_library_state();
                }
            }
            Cmd::RemoveHistory { id } => {
                if self.history_store.remove(id) {
                    self.save_history();
                    self.push_library_state();
                }
            }
            Cmd::ClearHistory => {
                if self.history_store.clear() {
                    self.save_history();
                    self.push_library_state();
                }
            }
            Cmd::OpenUrl { url, new_tab } => {
                if is_web_url(&url) {
                    if new_tab.unwrap_or(true) {
                        self.open_new_tab(Some(url));
                    } else {
                        self.dismiss_overlay();
                        self.navigate_active(&url);
                    }
                }
            }
            Cmd::ReopenTab => {
                self.reopen_closed_tab();
            }
            Cmd::DuplicateTab { id } => {
                self.duplicate_tab(id);
            }
            Cmd::ReloadTab { id } => {
                if let Some(view) = self.views.get(&id) {
                    let _ = view.reload();
                    if self.store.active_id() == Some(id) && self.overlay.is_none() {
                        self.focus_active_content();
                    }
                }
            }
            Cmd::CloseOtherTabs { id } => {
                self.close_other_tabs(id);
            }
            Cmd::TabMenu { id } => {
                self.show_tab_menu(id);
            }
            Cmd::SetTheme { theme } => {
                if self.settings.theme != theme {
                    self.settings.theme = theme;
                    save_settings(&self.settings);
                    self.apply_theme();
                    self.push_state();
                }
            }
            Cmd::DownloadsOpen => {
                self.open_downloads_overlay();
            }
            Cmd::DownloadsClose => {
                self.close_overlay();
            }
            Cmd::DownloadsClearDone => {
                if self.downloads.clear_finished() {
                    self.save_downloads();
                    self.push_downloads_state();
                }
            }
            Cmd::DownloadsOpenFolder { id } => {
                if let Some(path) = self.downloads.get(id).and_then(|item| item.path.as_deref()) {
                    open_download_folder(Path::new(path));
                }
            }
            Cmd::InstallPluginZip => {
                if let Some(archive) = dialog::pick_plugin_zip(self.owner_hwnd()) {
                    self.install_plugin_zip(&archive);
                }
            }
            Cmd::InstallPluginFolder => {
                if let Some(folder) = dialog::pick_plugin_folder(self.owner_hwnd()) {
                    self.install_plugin_folder(&folder);
                }
            }
            Cmd::SetPluginEnabled { id, enabled } => {
                self.set_plugin_enabled(&id, enabled);
            }
            Cmd::RemovePlugin { id } => {
                self.remove_plugin(&id);
            }
            Cmd::OpenPluginsDir => {
                plugins::open_dir(&self.plugins_dir);
            }
            Cmd::ReloadPlugins => {
                self.reload_plugins_list();
            }
            Cmd::CreateSamplePlugin => {
                self.create_sample_plugin();
            }
            Cmd::ToggleFullscreen => {
                self.toggle_fullscreen();
            }
            Cmd::Zoom { delta } => {
                self.change_zoom(Some(delta));
            }
            Cmd::ResetZoom => {
                self.change_zoom(None);
            }
            Cmd::Window { action } => {
                if action == WindowAction::Close {
                    self.shutdown();
                    return true;
                }
                self.window_action(action);
            }
            Cmd::DevTools => {
                self.dismiss_overlay();
                let target = match source {
                    Source::Content(id) => Some(id),
                    Source::Chrome | Source::Plugins | Source::Library | Source::Downloads => {
                        self.store.active_id()
                    }
                };
                if let Some(id) = target
                    && let Some(view) = self.views.get(&id)
                {
                    if view.is_devtools_open() {
                        view.close_devtools();
                    } else {
                        view.open_devtools();
                    }
                    self.focus_active_content();
                }
            }
        }
        false
    }

    fn on_resized(&mut self, size: PhysicalSize<u32>) {
        let logical = size.to_logical::<f64>(self.window.scale_factor());
        self.size = (logical.width, logical.height);
        self.apply_layout();

        let maximized = !self.fullscreen && self.window.is_maximized();
        if maximized != self.maximized {
            self.maximized = maximized;
            self.push_state();
        }
    }

    // ----- состояние для интерфейса -----

    fn snapshot(&self) -> StateSnapshot {
        let tabs = self
            .store
            .tabs()
            .iter()
            .map(|tab| {
                let (can_go_back, can_go_forward) = match self.views.get(&tab.id) {
                    Some(view) => (
                        view.can_go_back().unwrap_or(false),
                        view.can_go_forward().unwrap_or(false),
                    ),
                    None => (false, false),
                };
                TabSnapshot {
                    id: tab.id,
                    title: tab.title.clone(),
                    url: tab.url.clone(),
                    is_new_tab: tab.is_new_tab,
                    loading: tab.loading,
                    can_go_back,
                    can_go_forward,
                }
            })
            .collect();
        let bookmarked = self.store.active().is_some_and(|tab| {
            !tab.is_new_tab && !tab.url.is_empty() && self.bookmark_store.contains(&tab.url)
        });
        StateSnapshot {
            kind: "state",
            active: self.store.active_id(),
            tabs,
            maximized: !self.fullscreen && self.window.is_maximized(),
            fullscreen: self.fullscreen,
            search_engine: self.settings.search_engine,
            zoom: self.store.active().map(|tab| tab.zoom).unwrap_or(1.0),
            plugins_active: self.plugins.iter().filter(|p| p.is_usable()).count(),
            plugins_total: self.plugins.len(),
            plugins_open: self
                .overlay
                .as_ref()
                .is_some_and(|overlay| overlay.kind == OverlayKind::Plugins),
            library_open: self
                .overlay
                .as_ref()
                .is_some_and(|overlay| overlay.kind == OverlayKind::Library),
            downloads_open: self
                .overlay
                .as_ref()
                .is_some_and(|overlay| overlay.kind == OverlayKind::Downloads),
            bookmarked,
            theme: self.settings.theme,
            light: self.settings.theme.is_light(),
        }
    }

    fn push_state(&self) {
        if !self.chrome_ready {
            return;
        }
        let Some(chrome) = &self.chrome else {
            return;
        };
        let Ok(json) = serde_json::to_string(&self.snapshot()) else {
            return;
        };
        // JSON передаётся как строковый литерал, чтобы содержимое страниц не могло
        // сломать или подменить исполняемый скрипт.
        let Ok(literal) = serde_json::to_string(&json) else {
            return;
        };
        let script = format!(
            "window.__rustBrowserState && window.__rustBrowserState(JSON.parse({literal}))"
        );
        let _ = chrome.evaluate_script(&script);

        let title = self
            .store
            .active()
            .map(|tab| tab.title.trim())
            .filter(|title| !title.is_empty() && *title != NEW_TAB_TITLE)
            .map(|title| format!("{title} — RustBrowser"))
            .unwrap_or_else(|| "RustBrowser".to_string());
        self.window.set_title(&title);
    }

    fn push_plugins_state(&self) {
        let Some(overlay) = self
            .overlay
            .as_ref()
            .filter(|overlay| overlay.kind == OverlayKind::Plugins && overlay.ready)
        else {
            return;
        };
        let snapshot = PluginsSnapshot {
            kind: "plugins",
            plugins: &self.plugins,
            dir: self.plugins_dir.display().to_string(),
            notice: self.plugin_notice.as_ref(),
        };
        let Ok(json) = serde_json::to_string(&snapshot) else {
            return;
        };
        let Ok(literal) = serde_json::to_string(&json) else {
            return;
        };
        let script = format!(
            "window.__rustBrowserPluginsState && window.__rustBrowserPluginsState(JSON.parse({literal}))"
        );
        let _ = overlay.view.evaluate_script(&script);
    }

    /// Отправляет закладки и историю в WebView библиотеки, если она открыта.
    fn push_library_state(&self) {
        let Some(overlay) = self
            .overlay
            .as_ref()
            .filter(|overlay| overlay.kind == OverlayKind::Library && overlay.ready)
        else {
            return;
        };
        let snapshot = LibrarySnapshot {
            kind: "library",
            tab: self.library_tab,
            bookmarks: self.bookmark_store.items(),
            history: self.history_store.entries(),
            light: self.settings.theme.is_light(),
        };
        let Ok(json) = serde_json::to_string(&snapshot) else {
            return;
        };
        let Ok(literal) = serde_json::to_string(&json) else {
            return;
        };
        let script =
            format!("window.__rbLibraryState && window.__rbLibraryState(JSON.parse({literal}))");
        let _ = overlay.view.evaluate_script(&script);
    }

    /// Отправляет список загрузок в WebView менеджера загрузок, если он открыт.
    fn push_downloads_state(&self) {
        let Some(overlay) = self
            .overlay
            .as_ref()
            .filter(|overlay| overlay.kind == OverlayKind::Downloads && overlay.ready)
        else {
            return;
        };
        let snapshot = DownloadsSnapshot {
            kind: "downloads",
            items: self.downloads.items(),
            light: self.settings.theme.is_light(),
        };
        let Ok(json) = serde_json::to_string(&snapshot) else {
            return;
        };
        let Ok(literal) = serde_json::to_string(&json) else {
            return;
        };
        let script = format!(
            "window.__rbDownloadsState && window.__rbDownloadsState(JSON.parse({literal}))"
        );
        let _ = overlay.view.evaluate_script(&script);
    }

    /// Закрывает WebView до завершения процесса (контроллеры WebView2 должны
    /// уничтожаться раньше родительского окна).
    fn shutdown(&mut self) {
        self.save_session();
        self.overlay = None;
        self.views.clear();
        self.chrome = None;
    }
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

/// Каталог данных RustBrowser в профиле пользователя.
fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("RustBrowser")
}

/// Каталог данных WebView2 (куки, кэш, localStorage) в профиле пользователя.
fn data_dir() -> PathBuf {
    let dir = app_data_dir().join("WebView2");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Папка плагинов пользователя.
fn plugins_dir() -> PathBuf {
    let dir = app_data_dir().join("plugins");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Файл с настройками браузера (поисковая система, состояние плагинов).
fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

/// Читает настройки; при отсутствии или повреждении файла используются значения
/// по умолчанию (поиск Google — как в Chrome, плагины — по их plugin.json).
fn load_settings() -> Settings {
    storage::load_json::<Settings>(&settings_path())
}

fn save_settings(settings: &Settings) {
    storage::save_json(&settings_path(), settings);
}

/// Начальный размер окна в физических пикселях: не больше 1280×820 логических
/// пикселей и не больше 86% экрана основного монитора. На небольших экранах
/// с масштабированием 125–150% окно иначе не помещается на монитор.
///
/// Размер задаётся в физических пикселях, потому что `tao` по-разному приводит
/// логические единицы при создании окна и при последующем позиционировании.
fn initial_window_size(event_loop: &tao::event_loop::EventLoop<UserEvent>) -> PhysicalSize<u32> {
    const MAX_W: f64 = 1280.0;
    const MAX_H: f64 = 820.0;

    let monitor = event_loop
        .primary_monitor()
        .or_else(|| event_loop.available_monitors().next());
    let Some(monitor) = monitor else {
        return PhysicalSize::new(1280, 820);
    };

    let scale = monitor.scale_factor();
    let screen = monitor.size();
    if screen.width == 0 || screen.height == 0 {
        return PhysicalSize::new(1280, 820);
    }
    let width = (screen.width as f64 * 0.86).min(MAX_W * scale).max(320.0);
    let height = (screen.height as f64 * 0.86).min(MAX_H * scale).max(240.0);
    PhysicalSize::new(width.round() as u32, height.round() as u32)
}

/// Ставит окно по центру монитора, на котором оно оказалось.
fn center_window(window: &Window) {
    let Some(monitor) = window
        .current_monitor()
        .or_else(|| window.primary_monitor())
    else {
        return;
    };
    let outer = window.outer_size();
    let screen = monitor.size();
    let origin = monitor.position();
    if outer.width >= screen.width || outer.height >= screen.height {
        return;
    }
    let x = origin.x + (screen.width - outer.width) as i32 / 2;
    let y = origin.y + (screen.height - outer.height) as i32 / 2;
    window.set_outer_position(PhysicalPosition::new(x, y));
}

/// Подписывает WebView вкладки на события загрузок WebView2.
///
/// Загрузка не блокируется: `SetHandled`/`SetCancel` не вызываются, поэтому
/// WebView2 сохраняет файл обычным образом, а браузер только получает
/// уведомления о старте, прогрессе и завершении.
#[cfg(windows)]
fn attach_download_handlers(
    view: &WebView,
    proxy: EventLoopProxy<UserEvent>,
    next_id: Arc<AtomicU64>,
) -> webview2_com::Result<()> {
    use webview2_com::DownloadStartingEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_4;
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    let webview = view.webview();
    let webview4: ICoreWebView2_4 = webview.cast()?;
    let mut token = 0i64;
    let handler = DownloadStartingEventHandler::create(Box::new(move |_sender, args| {
        if let Some(args) = args {
            register_download(&args, &proxy, &next_id);
        }
        Ok(())
    }));
    unsafe { webview4.add_DownloadStarting(&handler, &mut token)? };
    Ok(())
}

/// Заводит запись о начавшейся загрузке и подписывается на её прогресс и
/// изменение состояния.
#[cfg(windows)]
fn register_download(
    args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadStartingEventArgs,
    proxy: &EventLoopProxy<UserEvent>,
    next_id: &AtomicU64,
) {
    use webview2_com::{BytesReceivedChangedEventHandler, StateChangedEventHandler, take_pwstr};
    use windows_core::PWSTR;

    let Ok(operation) = (unsafe { args.DownloadOperation() }) else {
        return;
    };

    let mut raw_url = PWSTR::null();
    let url = if unsafe { operation.Uri(&mut raw_url) }.is_ok() {
        take_pwstr(raw_url)
    } else {
        String::new()
    };

    let mut raw_path = PWSTR::null();
    let path = if unsafe { args.ResultFilePath(&mut raw_path) }.is_ok() {
        take_pwstr(raw_path)
    } else {
        String::new()
    };

    let (received, total) = operation_progress(&operation);
    let id = next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let _ = proxy.send_event(UserEvent::DownloadStarted {
        id,
        url,
        path,
        received,
        total,
    });

    let progress_proxy = proxy.clone();
    let progress_handler = BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(operation) = sender {
            let (received, total) = operation_progress(&operation);
            let _ = progress_proxy.send_event(UserEvent::DownloadProgress {
                id,
                received,
                total,
            });
        }
        Ok(())
    }));
    let mut progress_token = 0i64;
    let _ = unsafe { operation.add_BytesReceivedChanged(&progress_handler, &mut progress_token) };

    let state_proxy = proxy.clone();
    let state_handler = StateChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(operation) = sender {
            send_terminal_state(&operation, id, &state_proxy);
        }
        Ok(())
    }));
    let mut state_token = 0i64;
    let _ = unsafe { operation.add_StateChanged(&state_handler, &mut state_token) };
    // Если загрузка завершилась или прервалась до подписки на события,
    // состояние уже не IN_PROGRESS — фиксируем его сразу.
    send_terminal_state(&operation, id, proxy);
}

/// Отправляет в главный цикл итог загрузки, если операция уже завершена или
/// прервана. Для активной загрузки ничего не делает.
#[cfg(windows)]
fn send_terminal_state(
    operation: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadOperation,
    id: u64,
    proxy: &EventLoopProxy<UserEvent>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
    };

    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
    if unsafe { operation.State(&mut state) }.is_err()
        || state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
    {
        return;
    }
    let (received, total) = operation_progress(operation);
    let path = operation_path(operation);
    let status = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        "done"
    } else {
        "error"
    };
    let _ = proxy.send_event(UserEvent::DownloadFinished {
        id,
        received,
        total,
        path,
        status,
    });
}

#[cfg(windows)]
fn operation_progress(
    operation: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadOperation,
) -> (u64, Option<u64>) {
    let mut received = 0i64;
    let mut total = 0i64;
    let _ = unsafe { operation.BytesReceived(&mut received) };
    let _ = unsafe { operation.TotalBytesToReceive(&mut total) };
    (received.max(0) as u64, (total > 0).then_some(total as u64))
}

#[cfg(windows)]
fn operation_path(
    operation: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadOperation,
) -> Option<String> {
    use webview2_com::take_pwstr;
    use windows_core::PWSTR;

    let mut raw = PWSTR::null();
    unsafe { operation.ResultFilePath(&mut raw) }.ok()?;
    let path = take_pwstr(raw);
    (!path.is_empty()).then_some(path)
}

/// Открывает проводник с выделенным скачанным файлом (или его папкой, если
/// файл уже удалён).
fn open_download_folder(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = Command::new("explorer.exe");
        if path.exists() {
            let mut arg = std::ffi::OsString::from("/select,");
            arg.push(path.as_os_str());
            command.arg(arg);
        } else if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            command.arg(dir);
        } else {
            return;
        }
        let _ = command.creation_flags(CREATE_NO_WINDOW).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let initial_size = initial_window_size(&event_loop);
    let app_icon = icon::app_icon();
    let mut window_builder = WindowBuilder::new()
        .with_title("RustBrowser")
        .with_decorations(false)
        .with_inner_size(initial_size)
        .with_min_inner_size(LogicalSize::new(720.0, 480.0));
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowBuilderExtWindows;
        window_builder = window_builder
            .with_undecorated_shadow(true)
            .with_window_classname("RustBrowser");
        if let Some(icon) = app_icon.clone() {
            window_builder = window_builder.with_taskbar_icon(Some(icon));
        }
    }
    if let Some(icon) = app_icon {
        window_builder = window_builder.with_window_icon(Some(icon));
    }
    let window = window_builder.build(&event_loop)?;
    center_window(&window);

    let inner = window.inner_size();
    let logical = inner.to_logical::<f64>(window.scale_factor());
    let size = (logical.width, logical.height);

    let mut context = WebContext::new(Some(data_dir()));
    let settings = load_settings();
    let plugins_dir = plugins_dir();
    let overrides: HashMap<String, bool> = settings
        .plugin_states
        .iter()
        .map(|(id, enabled)| (id.clone(), *enabled))
        .collect();
    let plugins = plugins::load_plugins(&plugins_dir, &overrides);

    let proxy_chrome = proxy.clone();
    let chrome_builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(chrome_html())
        .with_bounds(Browser::chrome_bounds(size))
        .with_background_color((23, 26, 31, 255))
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            let _ = proxy_chrome.send_event(UserEvent::Ipc {
                source: Source::Chrome,
                body: req.body().clone(),
            });
        });
    #[cfg(windows)]
    let chrome_builder = {
        use wry::WebViewBuilderExtWindows;
        chrome_builder
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
    };
    let chrome = chrome_builder.build_as_child(&window)?;

    let mut browser = Browser::new(
        window,
        context,
        proxy,
        chrome,
        size,
        settings,
        app_data_dir(),
        plugins,
    );
    browser.restore_session(&Session::load(&app_data_dir().join("session.json")));

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    browser.shutdown();
                    *control_flow = ControlFlow::Exit;
                }
                WindowEvent::Resized(new_size) => browser.on_resized(new_size),
                WindowEvent::ScaleFactorChanged { new_inner_size, .. } => {
                    browser.on_resized(*new_inner_size);
                }
                _ => {}
            },
            Event::UserEvent(event) => {
                if browser.on_user_event(event) {
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_use_google_and_no_plugin_overrides() {
        let settings = Settings::default();
        assert_eq!(settings.search_engine, SearchEngine::Google);
        assert!(settings.plugin_states.is_empty());
        assert_eq!(settings.theme, Theme::Dark);
        assert!(!settings.theme.is_light());
    }

    #[test]
    fn old_settings_without_plugins_still_load() {
        let settings: Settings = serde_json::from_str(r#"{"search_engine":"duckduckgo"}"#).unwrap();
        assert_eq!(settings.search_engine, SearchEngine::DuckDuckGo);
        assert!(settings.plugin_states.is_empty());
        assert_eq!(settings.theme, Theme::Dark);
        let themed: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(themed.theme, Theme::Light);
        assert!(themed.theme.is_light());
        let system: Settings =
            serde_json::from_str(r#"{"search_engine":"google","theme":"system"}"#).unwrap();
        assert_eq!(system.theme, Theme::System);
        assert_eq!(system.search_engine, SearchEngine::Google);
    }

    #[test]
    fn settings_roundtrip_keeps_engine_and_plugin_states() {
        let mut settings = Settings {
            search_engine: SearchEngine::DuckDuckGo,
            theme: Theme::Light,
            ..Settings::default()
        };
        settings.plugin_states.insert("hello".to_string(), false);
        settings.plugin_states.insert("dark".to_string(), true);
        let json = serde_json::to_string(&settings).unwrap();
        let parsed: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, settings);
        assert_eq!(parsed.plugin_states.get("hello"), Some(&false));
        assert_eq!(parsed.plugin_states.get("dark"), Some(&true));
        assert_eq!(parsed.theme, Theme::Light);
    }

    #[test]
    fn newtab_html_embeds_theme_and_engine() {
        let light = newtab_html(SearchEngine::Google, true);
        assert!(light.contains("data-theme=\"light\""));
        assert!(light.contains("__rustBrowserSetTheme(true)"));
        assert!(light.contains("__rustBrowserSetSearch(\"google\")"));
        let dark = newtab_html(SearchEngine::DuckDuckGo, false);
        assert!(dark.contains("data-theme=\"dark\""));
        assert!(dark.contains("__rustBrowserSetTheme(false)"));
        assert!(dark.contains("__rustBrowserSetSearch(\"duckduckgo\")"));
    }

    #[test]
    fn corrupt_settings_fall_back_to_defaults() {
        let parsed = serde_json::from_str::<Settings>("{not json").ok();
        assert!(parsed.is_none());
        let settings = parsed.unwrap_or_default();
        assert_eq!(settings.search_engine, SearchEngine::Google);
        assert!(settings.plugin_states.is_empty());
        assert_eq!(settings.theme, Theme::Dark);
    }
}
