// SPDX-License-Identifier: MIT

//! Плагины RustBrowser.
//!
//! Плагин — это папка в каталоге `plugins` с файлом `plugin.json`:
//!
//! ```json
//! {
//!   "id": "my-plugin",
//!   "name": "Мой плагин",
//!   "version": "1.0.0",
//!   "description": "Что делает плагин",
//!   "script": "content.js",
//!   "styles": "content.css",
//!   "enabled": true
//! }
//! ```
//!
//! `script` выполняется на каждой странице, `styles` (необязательно) добавляются
//! как `<style>`. Включённость плагина хранится в настройках браузера.
//!
//! Установить плагин можно из ZIP-архива или из папки: файлы копируются в
//! `%LOCALAPPDATA%\RustBrowser\plugins\<id>`.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Максимальный размер файла плагина (скрипта или стилей).
const MAX_FILE_BYTES: u64 = 512 * 1024;
/// Максимальное количество плагинов в папке (защита от случайного мусора).
const MAX_PLUGINS: usize = 200;
/// Максимальный суммарный размер файлов одного плагина при установке.
const MAX_PLUGIN_TOTAL_BYTES: u64 = 5 * 1024 * 1024;
/// Максимальное количество файлов в одном плагине при установке.
const MAX_PLUGIN_FILES: usize = 100;

const SAMPLE_PLUGIN_JSON: &str = r#"{
  "id": "hello",
  "name": "Пример: приветствие",
  "version": "1.0.0",
  "description": "Показывает аккуратный значок в правом нижнем углу страниц — чтобы убедиться, что плагины работают.",
  "script": "content.js",
  "styles": "content.css",
  "enabled": true
}
"#;

const SAMPLE_PLUGIN_JS: &str = r#"(() => {
  const show = () => {
    if (!document.body || document.getElementById('rustbrowser-sample-badge')) {
      return;
    }
    const badge = document.createElement('div');
    badge.id = 'rustbrowser-sample-badge';
    badge.textContent = 'RustBrowser · плагин работает';
    document.body.appendChild(badge);
  };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', show, { once: true });
  } else {
    show();
  }
})();
"#;

const SAMPLE_PLUGIN_CSS: &str = r#"#rustbrowser-sample-badge {
  position: fixed;
  right: 18px;
  bottom: 18px;
  z-index: 2147483647;
  padding: 7px 13px;
  border: 1px solid rgba(246, 195, 68, 0.5);
  border-radius: 999px;
  background: rgba(20, 23, 30, 0.92);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4);
  color: #f6c344;
  font: 600 12px/1.2 "Segoe UI", system-ui, sans-serif;
  letter-spacing: 0.1px;
  pointer-events: none;
  animation: rustbrowser-sample-in 0.25s ease-out both;
}

@keyframes rustbrowser-sample-in {
  from {
    opacity: 0;
    transform: translateY(8px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
"#;

#[derive(Debug, Clone, Deserialize, Default)]
struct Manifest {
    id: Option<String>,
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    script: Option<String>,
    styles: Option<String>,
    enabled: Option<bool>,
}

/// Загруженный плагин. В снимок состояния для интерфейса не попадают
/// исходники скрипта и стилей — только метаданные и статус.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip)]
    pub script: String,
    #[serde(skip)]
    pub styles: String,
    /// Папка плагина на диске (в интерфейс не передаётся).
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Plugin {
    fn failed(id: String, name: Option<String>, error: impl Into<String>) -> Self {
        let error = error.into();
        Self {
            name: name.unwrap_or_else(|| id.clone()),
            id,
            version: String::new(),
            description: String::new(),
            enabled: false,
            error: Some(error),
            script: String::new(),
            styles: String::new(),
            dir: PathBuf::new(),
        }
    }

    /// Плагин включён и загружен без ошибок — его код можно внедрять в страницы.
    pub fn is_usable(&self) -> bool {
        self.enabled && self.error.is_none()
    }
}

/// Убирает UTF-8 BOM в начале файла (его часто добавляют Блокнот и редакторы
/// Windows, а `serde_json` такой префикс не принимает).
fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Разбирает содержимое `plugin.json`.
fn parse_manifest(text: &str) -> Result<Manifest, String> {
    serde_json::from_str::<Manifest>(strip_bom(text)).map_err(|err| format!("plugin.json: {err}"))
}

fn is_reserved_windows_name(id: &str) -> bool {
    let base = id.split('.').next().unwrap_or(id).to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && base.as_bytes()[3].is_ascii_digit())
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('.')
        && !id.ends_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !is_reserved_windows_name(id)
}

/// Превращает относительный путь из манифеста в путь внутри папки плагина.
/// Абсолютные пути, `..` и диски запрещены — плагин не может выйти из своей папки.
fn resolve_file(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim();
    if rel.is_empty() {
        return Err("не указан файл".to_string());
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(format!("путь «{rel}» должен быть относительным"));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            _ => return Err(format!("недопустимый путь «{rel}»")),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("недопустимый путь «{rel}»"));
    }
    Ok(dir.join(clean))
}

fn read_text_file(dir: &Path, rel: &str, label: &str) -> Result<String, String> {
    let path = resolve_file(dir, rel)?;
    let meta = std::fs::metadata(&path).map_err(|_| format!("{label}: файл «{rel}» не найден"))?;
    if !meta.is_file() {
        return Err(format!("{label}: «{rel}» — не файл"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "{label}: «{rel}» больше {} КБ",
            MAX_FILE_BYTES / 1024
        ));
    }
    std::fs::read_to_string(&path)
        .map(|text| strip_bom(&text).to_string())
        .map_err(|err| format!("{label}: не удалось прочитать «{rel}»: {err}"))
}

fn load_plugin(dir: &Path, folder: &str, overrides: &HashMap<String, bool>) -> Plugin {
    let manifest_path = dir.join("plugin.json");
    let text = match std::fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(_) => {
            return Plugin::failed(
                folder.to_string(),
                None,
                "нет файла plugin.json с описанием плагина",
            );
        }
    };
    let manifest = match parse_manifest(&text) {
        Ok(manifest) => manifest,
        Err(err) => return Plugin::failed(folder.to_string(), None, err),
    };

    let id = manifest
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or(folder)
        .to_string();
    if !is_valid_id(&id) {
        return Plugin::failed(
            folder.to_string(),
            manifest.name.clone(),
            format!(
                "недопустимый id «{id}»: разрешены латинские буквы, цифры, '-', '_' и '.'; \
                 id не может начинаться или заканчиваться точкой"
            ),
        );
    }
    let name = manifest
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(&id)
        .to_string();
    let version = manifest
        .version
        .as_deref()
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .unwrap_or("—")
        .to_string();
    let description = manifest
        .description
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let enabled = overrides
        .get(&id)
        .copied()
        .unwrap_or(manifest.enabled.unwrap_or(true));

    let script_rel = match manifest.script.as_deref().map(str::trim) {
        Some(rel) if !rel.is_empty() => rel,
        _ => {
            return Plugin::failed(id, Some(name), "в plugin.json не указан script");
        }
    };
    let script = match read_text_file(dir, script_rel, "script") {
        Ok(text) => text,
        Err(err) => return Plugin::failed(id, Some(name), err),
    };
    let styles = match manifest.styles.as_deref().map(str::trim) {
        Some(rel) if !rel.is_empty() => match read_text_file(dir, rel, "styles") {
            Ok(text) => text,
            Err(err) => return Plugin::failed(id, Some(name), err),
        },
        _ => String::new(),
    };

    Plugin {
        id,
        name,
        version,
        description,
        enabled,
        error: None,
        script,
        styles,
        dir: dir.to_path_buf(),
    }
}

/// Читает все плагины из каталога `dir`. `overrides` — сохранённые в настройках
/// значения включённости по id (имеют приоритет над `enabled` из `plugin.json`).
pub fn load_plugins(dir: &Path, overrides: &HashMap<String, bool>) -> Vec<Plugin> {
    let mut plugins = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return plugins;
    };
    let mut seen = HashSet::new();
    for entry in entries.flatten() {
        if plugins.len() >= MAX_PLUGINS {
            break;
        }
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let folder = entry.file_name().to_string_lossy().to_string();
        if folder.starts_with('.') {
            continue;
        }
        let mut plugin = load_plugin(&path, &folder, overrides);
        plugin.dir = path.clone();
        if plugin.error.is_none() && !seen.insert(plugin.id.clone()) {
            let message = format!("id «{}» уже занят другим плагином", plugin.id);
            plugin = Plugin::failed(plugin.id.clone(), Some(plugin.name.clone()), message);
            plugin.dir = path;
        }
        plugins.push(plugin);
    }
    plugins.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    plugins
}

/// Собирает стартовый скрипт для вкладки: базовые горячие клавиши плюс все
/// включённые плагины. Каждый плагин изолирован в IIFE и `try/catch`, чтобы его
/// ошибка не ломала страницу и остальные плагины.
pub fn build_init_script(base_js: &str, plugins: &[Plugin]) -> String {
    let mut out = String::with_capacity(base_js.len() + 256);
    out.push_str(base_js);
    for plugin in plugins.iter().filter(|plugin| plugin.is_usable()) {
        let id = serde_json::to_string(&plugin.id).unwrap_or_else(|_| "\"plugin\"".to_string());
        let name = serde_json::to_string(&plugin.name).unwrap_or_else(|_| "\"plugin\"".to_string());
        let comment_name: String = plugin
            .name
            .chars()
            .map(|c| {
                if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        out.push_str("\n;(() => {\n  try {\n");
        if !plugin.styles.trim().is_empty() {
            let css = serde_json::to_string(&plugin.styles).unwrap_or_else(|_| "\"\"".to_string());
            out.push_str(&format!(
                "    (() => {{\n      const css = {css};\n      const add = () => {{\n        const style = document.createElement('style');\n        style.dataset.rustbrowserPlugin = {id};\n        style.textContent = css;\n        (document.head || document.documentElement || document).appendChild(style);\n      }};\n      if (document.head || document.documentElement) add();\n      else document.addEventListener('DOMContentLoaded', add, {{ once: true }});\n    }})();\n"
            ));
        }
        out.push_str(&format!(
            "    (() => {{\n      // Плагин: {comment_name}\n{}\n    }})();\n  }} catch (err) {{\n    console.error('RustBrowser: ошибка плагина ' + {name} + ':', err);\n  }}\n}})();\n",
            plugin.script
        ));
    }
    out
}

/// Открывает папку плагинов в системном проводнике.
pub fn open_dir(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

/// Находит корень плагина: папку с `plugin.json` (саму `dir` или единственную
/// вложенную папку с манифестом — так обычно устроены ZIP-архивы).
pub fn find_plugin_root(dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_dir() {
        return Err("выбранная папка не существует".to_string());
    }
    if dir.join("plugin.json").is_file() {
        return Ok(dir.to_path_buf());
    }
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("plugin.json").is_file() {
                found.push(path);
            }
        }
    }
    match found.len() {
        0 => Err("в папке нет plugin.json с описанием плагина".to_string()),
        1 => Ok(found.remove(0)),
        _ => Err("в архиве несколько плагинов — устанавливайте их по одному".to_string()),
    }
}

/// Распаковывает ZIP-архив во временную папку `dest`.
pub fn extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(archive)
        .map_err(|_| "выбранный ZIP-архив не найден или недоступен".to_string())?;
    if !meta.is_file() {
        return Err("выбранный путь не является файлом".to_string());
    }
    if meta.len() > 50 * 1024 * 1024 {
        return Err("архив больше 50 МБ — это слишком много для плагина".to_string());
    }
    std::fs::create_dir_all(dest)
        .map_err(|err| format!("не удалось создать временную папку: {err}"))?;

    let mut command = if cfg!(windows) {
        let system_tar = std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join("System32").join("tar.exe"))
            .filter(|path| path.is_file());
        match system_tar {
            Some(path) => std::process::Command::new(path),
            None => std::process::Command::new("tar"),
        }
    } else {
        std::process::Command::new("tar")
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .output()
        .map_err(|err| format!("не удалось запустить распаковку ZIP: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        return Err(if message.is_empty() {
            "не удалось распаковать ZIP-архив".to_string()
        } else {
            format!("не удалось распаковать ZIP-архив: {message}")
        });
    }
    Ok(())
}

/// Собирает список файлов плагина (относительный путь, размер) с ограничениями.
fn collect_plugin_files(root: &Path) -> Result<Vec<(PathBuf, u64)>, String> {
    fn walk(
        root: &Path,
        rel: &Path,
        out: &mut Vec<(PathBuf, u64)>,
        total: &mut u64,
    ) -> Result<(), String> {
        let dir = if rel.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        let entries = std::fs::read_dir(&dir)
            .map_err(|err| format!("не удалось прочитать папку «{}»: {err}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| format!("ошибка чтения файлов плагина: {err}"))?;
            let file_type = entry
                .file_type()
                .map_err(|err| format!("ошибка чтения файлов плагина: {err}"))?;
            let child_rel = rel.join(entry.file_name());
            if file_type.is_symlink() {
                return Err(format!(
                    "плагин содержит символическую ссылку «{}» — это не поддерживается",
                    child_rel.display()
                ));
            }
            if file_type.is_dir() {
                walk(root, &child_rel, out, total)?;
            } else if file_type.is_file() {
                if out.len() >= MAX_PLUGIN_FILES {
                    return Err(format!(
                        "в плагине больше {MAX_PLUGIN_FILES} файлов — это слишком много"
                    ));
                }
                let len = entry
                    .metadata()
                    .map_err(|err| format!("ошибка чтения файлов плагина: {err}"))?
                    .len();
                *total = total.saturating_add(len);
                if *total > MAX_PLUGIN_TOTAL_BYTES {
                    return Err(format!(
                        "размер плагина больше {} МБ — это слишком много",
                        MAX_PLUGIN_TOTAL_BYTES / (1024 * 1024)
                    ));
                }
                out.push((child_rel, len));
            }
        }
        Ok(())
    }

    let mut out = Vec::new();
    let mut total = 0;
    walk(root, Path::new(""), &mut out, &mut total)?;
    Ok(out)
}

/// Удаляет папку плагина (только непосредственного потомка `plugins_root`).
pub fn remove_plugin(plugin_dir: &Path, plugins_root: &Path) -> Result<(), String> {
    let root = std::fs::canonicalize(plugins_root)
        .map_err(|err| format!("папка плагинов недоступна: {err}"))?;
    let dir =
        std::fs::canonicalize(plugin_dir).map_err(|_| "папка плагина не найдена".to_string())?;
    if dir.parent() != Some(root.as_path()) {
        return Err("отказ: путь плагина находится вне папки плагинов".to_string());
    }
    std::fs::remove_dir_all(&dir).map_err(|err| format!("не удалось удалить плагин: {err}"))
}

/// Устанавливает (или обновляет) плагин из папки `source` в каталог `plugins_root`.
///
/// Плагин сначала копируется во временную папку и проверяется, и только потом
/// заменяет старую версию с тем же `id`.
pub fn install_from_dir(
    source: &Path,
    plugins_root: &Path,
    overrides: &HashMap<String, bool>,
) -> Result<Plugin, String> {
    let root = find_plugin_root(source)?;
    let candidate = load_plugin(&root, "plugin", overrides);
    if let Some(err) = candidate.error {
        return Err(err);
    }
    let id = candidate.id.clone();
    let files = collect_plugin_files(&root)?;
    std::fs::create_dir_all(plugins_root)
        .map_err(|err| format!("не удалось создать папку плагинов: {err}"))?;

    let staging = plugins_root.join(format!(".staging-{}", unique_suffix()));
    let copy_result = (|| -> Result<Plugin, String> {
        std::fs::create_dir_all(&staging)
            .map_err(|err| format!("не удалось подготовить установку: {err}"))?;
        for (rel, _) in &files {
            let from = root.join(rel);
            let to = staging.join(rel);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| format!("не удалось скопировать файлы плагина: {err}"))?;
            }
            std::fs::copy(&from, &to)
                .map_err(|err| format!("не удалось скопировать файлы плагина: {err}"))?;
        }
        let staged = load_plugin(&staging, &id, overrides);
        if let Some(err) = staged.error {
            return Err(format!(
                "после копирования плагин не прошёл проверку: {err}"
            ));
        }
        Ok(staged)
    })();

    let mut installed = match copy_result {
        Ok(plugin) => plugin,
        Err(err) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(err);
        }
    };

    // Заменяем предыдущую версию с тем же id (папка могла называться иначе).
    let existing = load_plugins(plugins_root, overrides);
    if let Some(old) = existing
        .iter()
        .find(|plugin| plugin.id == id && plugin.error.is_none())
        && let Err(err) = remove_plugin(&old.dir, plugins_root)
    {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }
    let dest = plugins_root.join(&id);
    if dest.exists()
        && let Err(err) = remove_plugin(&dest, plugins_root)
    {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&staging, &dest) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("не удалось установить плагин: {err}"));
    }
    installed.dir = dest;
    Ok(installed)
}

/// Создаёт в папке плагинов демонстрационный плагин `hello`.
pub fn create_sample_plugin(plugins_root: &Path) -> Result<PathBuf, String> {
    let dir = plugins_root.join("hello");
    if dir.exists() {
        return Err("Пример уже установлен — сначала удалите плагин «hello»".to_string());
    }
    std::fs::create_dir_all(&dir)
        .map_err(|err| format!("не удалось создать папку плагина: {err}"))?;
    let result = (|| -> Result<(), String> {
        std::fs::write(dir.join("plugin.json"), SAMPLE_PLUGIN_JSON)
            .map_err(|err| format!("не удалось записать plugin.json: {err}"))?;
        std::fs::write(dir.join("content.js"), SAMPLE_PLUGIN_JS)
            .map_err(|err| format!("не удалось записать content.js: {err}"))?;
        std::fs::write(dir.join("content.css"), SAMPLE_PLUGIN_CSS)
            .map_err(|err| format!("не удалось записать content.css: {err}"))?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(dir),
        Err(err) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustbrowser_plugins_{tag}_{}", unique_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn plugin(id: &str, enabled: bool) -> Plugin {
        Plugin {
            id: id.to_string(),
            name: format!("Плагин {id}"),
            version: "1.0.0".to_string(),
            description: String::new(),
            enabled,
            error: None,
            script: "window.__pluginRan = true;".to_string(),
            styles: String::new(),
            dir: PathBuf::new(),
        }
    }

    fn write_plugin(dir: &Path, id: &str, version: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            format!(
                r#"{{"id":"{id}","name":"Плагин {id}","version":"{version}","script":"content.js"}}"#
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("content.js"),
            format!("window.__ver = '{version}';"),
        )
        .unwrap();
    }

    #[test]
    fn manifest_parses_required_fields() {
        let manifest =
            parse_manifest(r#"{"id":"test","name":"Тест","script":"content.js"}"#).unwrap();
        assert_eq!(manifest.id.as_deref(), Some("test"));
        assert_eq!(manifest.name.as_deref(), Some("Тест"));
        assert_eq!(manifest.script.as_deref(), Some("content.js"));
        assert!(parse_manifest("not json").is_err());
        assert!(parse_manifest("[]").is_err());
    }

    #[test]
    fn manifest_with_bom_is_accepted() {
        let manifest =
            parse_manifest("\u{feff}{\"id\":\"bom\",\"name\":\"С BOM\",\"script\":\"content.js\"}")
                .unwrap();
        assert_eq!(manifest.id.as_deref(), Some("bom"));
        assert_eq!(manifest.name.as_deref(), Some("С BOM"));
        assert_eq!(strip_bom("\u{feff}abc"), "abc");
        assert_eq!(strip_bom("abc"), "abc");
    }

    #[test]
    fn plugin_ids_are_validated() {
        for good in ["hello", "my-plugin", "a.b_c-1"] {
            assert!(is_valid_id(good), "{good}");
        }
        for bad in [
            "",
            ".hidden",
            "trailing.",
            "with space",
            "slash/id",
            "..",
            "CON",
            "com1",
            "lpt9.log",
            "кириллица",
        ] {
            assert!(!is_valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn resolve_file_rejects_escape_paths() {
        let dir = Path::new("plugins").join("demo");
        assert_eq!(
            resolve_file(&dir, "content.js").unwrap(),
            dir.join("content.js")
        );
        assert_eq!(
            resolve_file(&dir, "sub/content.js").unwrap(),
            dir.join("sub").join("content.js")
        );
        assert!(resolve_file(&dir, "../secret.js").is_err());
        assert!(resolve_file(&dir, "..\\secret.js").is_err());
        assert!(resolve_file(&dir, "/etc/passwd").is_err());
        assert!(resolve_file(&dir, "").is_err());
        assert!(resolve_file(&dir, ".").is_err());
    }

    #[test]
    fn init_script_includes_only_enabled_valid_plugins() {
        let on = plugin("on", true);
        let off = plugin("off", false);
        let mut broken = plugin("broken", true);
        broken.error = Some("ошибка".to_string());

        let script = build_init_script("/* base */", &[on, off, broken]);
        assert!(script.starts_with("/* base */"));
        assert!(script.contains("window.__pluginRan = true;"));
        assert_eq!(script.matches("window.__pluginRan").count(), 1);
        assert!(!script.contains("\"off\""));
        assert!(!script.contains("broken"));
    }

    #[test]
    fn init_script_escapes_styles_and_wraps_in_try() {
        let mut p = plugin("styled", true);
        p.styles = "body { content: \"</style>\\\"; }\n".to_string();
        let script = build_init_script("", &[p]);
        assert!(script.contains("try {"));
        assert!(script.contains("catch (err)"));
        assert!(script.contains("style.dataset.rustbrowserPlugin"));
        // Стили передаются как JSON-строка, а не сырой текст.
        assert!(script.contains(r#"const css = "body { content: \"</style>\\\"; }\n";"#));
    }

    #[test]
    fn init_script_sanitizes_plugin_name_in_comment() {
        let mut p = plugin("named", true);
        p.name = "Имя\nwindow.hacked = true;//".to_string();
        let script = build_init_script("", &[p]);
        assert!(script.contains("// Плагин: Имя window.hacked = true;//"));
        // В комментарии нет перевода строки, а в JSON-строке имя экранировано.
        assert_eq!(script.matches("// Плагин: Имя").count(), 1);
        assert!(script.contains(r#""Имя\nwindow.hacked = true;//""#));
        assert!(!script.contains("// Плагин: Имя\n"));
    }

    #[test]
    fn init_script_sanitizes_unicode_line_separators() {
        let mut p = plugin("sep", true);
        p.name = "A\u{2028}B\u{2029}C".to_string();
        let script = build_init_script("", &[p]);
        assert!(script.contains("// Плагин: A B C\n"));
    }

    #[test]
    fn load_plugins_reads_manifests_and_overrides() {
        let base = temp_dir("load");
        let good = base.join("good");
        let broken = base.join("broken");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(
            good.join("plugin.json"),
            r#"{"id":"good","name":"Хороший","version":"2.0.0","script":"content.js","styles":"content.css","enabled":true}"#,
        )
        .unwrap();
        std::fs::write(good.join("content.js"), "console.log('ok');").unwrap();
        std::fs::write(good.join("content.css"), "body { color: red; }").unwrap();
        std::fs::write(broken.join("plugin.json"), r#"{"id":"broken"}"#).unwrap();

        let mut overrides = HashMap::new();
        overrides.insert("good".to_string(), false);
        let plugins = load_plugins(&base, &overrides);
        assert_eq!(plugins.len(), 2);
        let good_plugin = plugins.iter().find(|p| p.id == "good").unwrap();
        assert_eq!(good_plugin.name, "Хороший");
        assert_eq!(good_plugin.version, "2.0.0");
        assert!(!good_plugin.enabled);
        assert!(good_plugin.error.is_none());
        assert_eq!(good_plugin.script, "console.log('ok');");
        assert_eq!(good_plugin.styles, "body { color: red; }");
        assert_eq!(good_plugin.dir, good);
        let broken_plugin = plugins.iter().find(|p| p.id == "broken").unwrap();
        assert!(broken_plugin.error.is_some());
        assert!(!broken_plugin.enabled);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn find_plugin_root_handles_direct_and_wrapped_dirs() {
        let base = temp_dir("find");
        let direct = base.join("direct");
        write_plugin(&direct, "direct", "1.0.0");
        assert_eq!(find_plugin_root(&direct).unwrap(), direct);

        let wrapped = base.join("wrapped");
        let inner = wrapped.join("my-plugin");
        write_plugin(&inner, "wrapped", "1.0.0");
        assert_eq!(find_plugin_root(&wrapped).unwrap(), inner);

        let empty = base.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(find_plugin_root(&empty).is_err());

        let many = base.join("many");
        write_plugin(&many.join("one"), "one", "1.0.0");
        write_plugin(&many.join("two"), "two", "1.0.0");
        assert!(find_plugin_root(&many).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn install_updates_and_removes_plugin() {
        let base = temp_dir("install");
        let plugins_root = base.join("plugins");
        let src = base.join("src");
        write_plugin(&src, "demo", "1.0.0");

        let installed = install_from_dir(&src, &plugins_root, &HashMap::new()).unwrap();
        assert_eq!(installed.id, "demo");
        assert_eq!(installed.version, "1.0.0");
        assert!(plugins_root.join("demo").join("plugin.json").is_file());
        assert_eq!(
            load_plugins(&plugins_root, &HashMap::new())
                .iter()
                .find(|p| p.id == "demo")
                .unwrap()
                .version,
            "1.0.0"
        );

        // Обновление с тем же id заменяет старую версию, а не создаёт дубль.
        write_plugin(&src, "demo", "2.0.0");
        let updated = install_from_dir(&src, &plugins_root, &HashMap::new()).unwrap();
        assert_eq!(updated.version, "2.0.0");
        let all = load_plugins(&plugins_root, &HashMap::new());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].version, "2.0.0");
        assert_eq!(all[0].script, "window.__ver = '2.0.0';");

        remove_plugin(&installed.dir, &plugins_root).unwrap();
        assert!(load_plugins(&plugins_root, &HashMap::new()).is_empty());

        // Нельзя удалить что-то вне папки плагинов.
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        assert!(remove_plugin(&outside, &plugins_root).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn install_rejects_broken_plugin_and_cleans_staging() {
        let base = temp_dir("broken");
        let plugins_root = base.join("plugins");
        let src = base.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("plugin.json"),
            r#"{"id":"bad","script":"missing.js"}"#,
        )
        .unwrap();
        let err = install_from_dir(&src, &plugins_root, &HashMap::new()).unwrap_err();
        assert!(err.contains("не найден"), "{err}");
        assert!(!plugins_root.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sample_plugin_is_created_and_loaded() {
        let base = temp_dir("sample");
        let plugins_root = base.join("plugins");
        let dir = create_sample_plugin(&plugins_root).unwrap();
        assert_eq!(dir, plugins_root.join("hello"));
        assert!(create_sample_plugin(&plugins_root).is_err());

        let plugins = load_plugins(&plugins_root, &HashMap::new());
        assert_eq!(plugins.len(), 1);
        let sample = &plugins[0];
        assert_eq!(sample.id, "hello");
        assert!(sample.error.is_none());
        assert!(sample.enabled);
        assert!(sample.script.contains("rustbrowser-sample-badge"));
        assert!(sample.styles.contains("rustbrowser-sample-badge"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
