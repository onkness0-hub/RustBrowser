// SPDX-License-Identifier: MIT

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! RustBrowser — лёгкий браузер на Rust.
//!
//! Окно создаётся через `tao`, содержимое — через `wry` (на Windows это WebView2).
//! Собственный интерфейс браузера (вкладки, адресная строка, кнопки окна) — это
//! отдельный «служебный» WebView с локальным HTML; каждая вкладка — свой WebView
//! поверх области контента. Обмен сообщениями идёт через IPC (`window.ipc`).

mod dialog;
mod icon;
mod plugins;
mod tabs;
mod url;
mod zoom;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Fullscreen, Window, WindowBuilder};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

use plugins::Plugin;
use tabs::{CloseOutcome, NEW_TAB_TITLE, TabStore};
use url::{SearchEngine, is_web_url, resolve_input};

/// Высота панели браузера (полоса вкладок 40 + панель навигации 44).
const CHROME_HEIGHT: f64 = 84.0;

const CHROME_BODY: &str = include_str!("../assets/chrome.html");
const CHROME_CSS: &str = include_str!("../assets/chrome.css");
const CHROME_JS: &str = include_str!("../assets/chrome.js");
const NEWTAB_HTML: &str = include_str!("../assets/newtab.html");
const PLUGINS_HTML: &str = include_str!("../assets/plugins.html");
/// Скрипт, внедряемый в каждую веб-страницу: горячие клавиши браузера.
const CONTENT_KEYS_JS: &str = include_str!("../assets/content.js");

fn chrome_html() -> String {
    format!(
        "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\">\
         <title>RustBrowser</title><style>{CHROME_CSS}</style></head>\
         <body>{CHROME_BODY}<script>{CHROME_JS}</script></body></html>"
    )
}

/// HTML стартовой страницы с применённой поисковой системой.
fn newtab_html(engine: SearchEngine) -> String {
    format!(
        "{NEWTAB_HTML}\n<script>window.__rustBrowserSetSearch && window.__rustBrowserSetSearch(\"{}\");</script>",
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

/// Откуда пришла команда: из панели браузера, со страницы или из менеджера плагинов.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Chrome,
    Content(u64),
    Plugins,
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

/// Настройки браузера, которые сохраняются в `%LOCALAPPDATA%\RustBrowser\settings.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Settings {
    search_engine: SearchEngine,
    /// Включённость плагинов по id (переопределяет `enabled` из plugin.json).
    plugin_states: HashMap<String, bool>,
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
    plugins_dir: PathBuf,
    plugins: Vec<Plugin>,
    plugins_overlay: Option<WebView>,
    plugins_overlay_ready: bool,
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
        plugins_dir: PathBuf,
        plugins: Vec<Plugin>,
    ) -> Self {
        let maximized = window.is_maximized();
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
            plugins_dir,
            plugins,
            plugins_overlay: None,
            plugins_overlay_ready: false,
            plugin_notice: None,
            plugin_notice_seq: 0,
        }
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
        let init_script = plugins::build_init_script(CONTENT_KEYS_JS, &self.plugins);
        let initial_engine = self.settings.search_engine;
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
                .with_html(newtab_html(initial_engine))
                .build_as_child(&self.window)?,
        };
        let _ = view.zoom(zoom_level);
        Ok(view)
    }

    /// Показывает WebView активной вкладки и прячет остальные.
    /// Если открыт менеджер плагинов, все вкладки скрыты под его оверлеем.
    fn sync_active_view(&self) {
        let active = self.store.active_id();
        let bounds = self.content_bounds();
        let overlay_open = self.plugins_overlay.is_some();
        for (id, view) in &self.views {
            if Some(*id) == active {
                let _ = view.set_bounds(bounds);
                let _ = view.set_visible(!overlay_open);
            } else {
                let _ = view.set_visible(false);
            }
        }
        if let Some(overlay) = &self.plugins_overlay {
            let _ = overlay.set_bounds(bounds);
            let _ = overlay.set_visible(true);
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

    /// Фокус на то, что сейчас видно пользователю: оверлей плагинов, адресная
    /// строка новой вкладки или содержимое активной вкладки.
    fn focus_active_page(&self) {
        if let Some(overlay) = &self.plugins_overlay {
            let _ = overlay.focus();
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

    fn open_new_tab(&mut self, url: Option<String>) {
        self.dismiss_plugins_overlay();
        let id = self.store.open_new_tab(url.as_deref());
        match self.create_content_view(id, url, true) {
            Ok(view) => {
                self.views.insert(id, view);
            }
            Err(err) => {
                eprintln!("RustBrowser: не удалось создать вкладку: {err}");
                let _ = self.store.close(id);
                return;
            }
        }
        self.sync_active_view();
        self.focus_active_page();
        self.push_state();
    }

    fn close_tab(&mut self, id: u64) {
        match self.store.close(id) {
            CloseOutcome::NotFound => {}
            CloseOutcome::Closed { new_active } => {
                self.views.remove(&id);
                self.sync_active_view();
                if new_active.is_some() {
                    self.focus_active_content();
                }
                self.push_state();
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
            }
        }
    }

    // ----- оверлей менеджера плагинов -----

    fn open_plugins_overlay(&mut self) {
        if self.plugins_overlay.is_some() {
            self.focus_active_page();
            return;
        }
        let proxy_ipc = self.proxy.clone();
        let bounds = self.content_bounds();
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_html(PLUGINS_HTML)
            .with_bounds(bounds)
            .with_visible(true)
            .with_background_color((20, 23, 29, 255))
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let _ = proxy_ipc.send_event(UserEvent::Ipc {
                    source: Source::Plugins,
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
        match builder.build_as_child(&self.window) {
            Ok(view) => {
                self.plugins_overlay = Some(view);
                self.plugins_overlay_ready = false;
                self.plugin_notice = None;
                self.sync_active_view();
                self.push_state();
            }
            Err(err) => {
                eprintln!("RustBrowser: не удалось открыть менеджер плагинов: {err}");
            }
        }
    }

    /// Закрывает оверлей плагинов, возвращая активную вкладку на экран.
    /// Новое состояние панели отправляется, если оверлей действительно был открыт.
    fn dismiss_plugins_overlay(&mut self) {
        if self.plugins_overlay.take().is_some() {
            self.plugins_overlay_ready = false;
            self.plugin_notice = None;
            self.sync_active_view();
            self.push_state();
        }
    }

    fn close_plugins_overlay(&mut self) {
        let had_overlay = self.plugins_overlay.is_some();
        self.dismiss_plugins_overlay();
        if had_overlay {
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
        if self.plugins_overlay.is_none() {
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
    }

    fn toggle_fullscreen(&mut self) {
        let entering = self.window.fullscreen().is_none();
        if entering {
            self.dismiss_plugins_overlay();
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
        self.dismiss_plugins_overlay();
        if self.store.cycle(delta).is_some() {
            self.sync_active_view();
            self.focus_active_content();
            self.push_state();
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
            UserEvent::NavStarted { tab, url } => {
                if self.store.navigate(tab, &url) {
                    self.push_state();
                }
                false
            }
            UserEvent::TitleChanged { tab, title } => {
                if self.store.set_title(tab, &title) {
                    self.push_state();
                }
                false
            }
            UserEvent::PageLoad { tab, event, url } => {
                let changed = match event {
                    PageLoadEvent::Started => is_web_url(&url) && self.store.navigate(tab, &url),
                    // `about:blank` — это либо созданная через `with_html` стартовая
                    // страница, либо возврат на неё кнопкой «Назад».
                    PageLoadEvent::Finished if url == "about:blank" => {
                        self.apply_search_engine_to_tab(tab);
                        self.store.restore_new_tab(tab)
                    }
                    PageLoadEvent::Finished => self.store.load_finished(tab, &url),
                };
                if changed {
                    self.push_state();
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
                if self.plugins_overlay.is_some() {
                    self.plugins_overlay_ready = true;
                    self.push_plugins_state();
                    self.focus_active_page();
                }
            }
            Cmd::Navigate { input } => {
                self.dismiss_plugins_overlay();
                if let Some(target) = resolve_input(&input, self.settings.search_engine) {
                    self.navigate_active(&target);
                } else if source == Source::Chrome {
                    self.push_state();
                    self.focus_active_content();
                }
            }
            Cmd::Back => {
                self.dismiss_plugins_overlay();
                self.with_active_view(|view| {
                    let _ = view.go_back();
                });
                self.focus_active_content();
            }
            Cmd::Forward => {
                self.dismiss_plugins_overlay();
                self.with_active_view(|view| {
                    let _ = view.go_forward();
                });
                self.focus_active_content();
            }
            Cmd::Reload => {
                self.dismiss_plugins_overlay();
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
                self.dismiss_plugins_overlay();
                let id = id.or_else(|| self.store.active_id());
                if let Some(id) = id {
                    self.close_tab(id);
                }
            }
            Cmd::ActivateTab { id } => {
                let had_overlay = self.plugins_overlay.is_some();
                self.dismiss_plugins_overlay();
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
                let had_overlay = self.plugins_overlay.is_some();
                self.dismiss_plugins_overlay();
                if self.store.select_index(index) {
                    self.sync_active_view();
                    self.focus_active_content();
                    self.push_state();
                } else if had_overlay {
                    self.focus_active_content();
                }
            }
            Cmd::SelectLast => {
                let had_overlay = self.plugins_overlay.is_some();
                self.dismiss_plugins_overlay();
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
                    self.dismiss_plugins_overlay();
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
                self.close_plugins_overlay();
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
                self.dismiss_plugins_overlay();
                let target = match source {
                    Source::Content(id) => Some(id),
                    Source::Chrome | Source::Plugins => self.store.active_id(),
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
            plugins_open: self.plugins_overlay.is_some(),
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
        if !self.plugins_overlay_ready {
            return;
        }
        let Some(overlay) = &self.plugins_overlay else {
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
        let _ = overlay.evaluate_script(&script);
    }

    /// Закрывает WebView до завершения процесса (контроллеры WebView2 должны
    /// уничтожаться раньше родительского окна).
    fn shutdown(&mut self) {
        self.plugins_overlay = None;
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
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
        .unwrap_or_default()
}

fn save_settings(settings: &Settings) {
    let dir = app_data_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(settings) {
        let _ = std::fs::write(settings_path(), text);
    }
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
        plugins_dir,
        plugins,
    );
    browser.open_new_tab(None);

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
    }

    #[test]
    fn old_settings_without_plugins_still_load() {
        let settings: Settings = serde_json::from_str(r#"{"search_engine":"duckduckgo"}"#).unwrap();
        assert_eq!(settings.search_engine, SearchEngine::DuckDuckGo);
        assert!(settings.plugin_states.is_empty());
    }

    #[test]
    fn settings_roundtrip_keeps_engine_and_plugin_states() {
        let mut settings = Settings {
            search_engine: SearchEngine::DuckDuckGo,
            ..Settings::default()
        };
        settings.plugin_states.insert("hello".to_string(), false);
        settings.plugin_states.insert("dark".to_string(), true);
        let json = serde_json::to_string(&settings).unwrap();
        let parsed: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, settings);
        assert_eq!(parsed.plugin_states.get("hello"), Some(&false));
        assert_eq!(parsed.plugin_states.get("dark"), Some(&true));
    }

    #[test]
    fn corrupt_settings_fall_back_to_defaults() {
        let parsed = serde_json::from_str::<Settings>("{not json").ok();
        assert!(parsed.is_none());
        let settings = parsed.unwrap_or_default();
        assert_eq!(settings.search_engine, SearchEngine::Google);
        assert!(settings.plugin_states.is_empty());
    }
}
