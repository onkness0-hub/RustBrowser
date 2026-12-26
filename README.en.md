<!-- SPDX-License-Identifier: MIT -->

# RustBrowser

**A lightweight Windows browser built with Rust and WebView2: tabs, bookmarks, history, plugins, downloads, themes and fullscreen mode.**

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform: Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6?logo=windows&logoColor=white)](#requirements)
[![Version: 1.1.0](https://img.shields.io/badge/version-1.1.0-brightgreen)](CHANGELOG.md)
[![Open Source](https://img.shields.io/badge/Open%20Source-%E2%9D%A4-red)](#license)
[![GitHub: onkness0-hub/RustBrowser](https://img.shields.io/badge/GitHub-onkness0--hub%2FRustBrowser-181717?logo=github&logoColor=white)](https://github.com/onkness0-hub/RustBrowser)

[Русский](README.md) · **English**

![RustBrowser main window](docs/screenshots/main.png)

RustBrowser is an open-source browser for Windows 10/11 written in **Rust** and powered by
the system **Microsoft Edge WebView2** runtime. The window is created with
[`tao`](https://crates.io/crates/tao), web content is rendered with
[`wry`](https://crates.io/crates/wry), and the entire browser UI (tabs, address bar, window
controls, settings, library, plugin manager, download manager) is written in HTML/CSS/JS and embedded straight
into the executable. No external resources, no installer: a single exe, MIT license, open source.

## Contents

- [Features](#features)
- [Quick start](#quick-start)
- [Library and themes](#library-and-themes)
- [Plugins](#plugins)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Building from source](#building-from-source)
- [Project layout](#project-layout)
- [Testing and CI](#testing-and-ci)
- [Releases](#releases)
- [Roadmap](#roadmap)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)

## Features

- **Tabs** — open (`+`, `Ctrl+T`), close (`×`, middle mouse button, `Ctrl+W`), switch by
  click, `Ctrl+Tab` / `Ctrl+Shift+Tab`, `Ctrl+1…8`, `Ctrl+9` (last tab). Closing the last
  tab opens a fresh new tab. Right-clicking a tab opens a menu: **Reload**, **Duplicate**,
  **Close tab**, **Close other tabs**. The last 20 closed web tabs can be reopened with
  `Ctrl+Shift+T`. See [Tab menu](#tab-menu).
- **Session restore** — on the next launch the browser reopens the tabs from the previous
  session (up to 30), the active tab and each tab's zoom level. If nothing was saved, a
  single new tab opens.
- **Bookmarks** — the star in the address bar or `Ctrl+D` adds the current page to bookmarks
  and removes it on a second press. Up to 2000 bookmarks are stored in `bookmarks.json`.
- **Browsing history** — visited web pages are recorded automatically (up to 1000 entries;
  revisiting a page moves the entry to the top and refreshes its time and title). Stored
  only on this computer, in `history.json`.
- **Library** — the clock button on the toolbar, or `Ctrl+H` (history) / `Ctrl+Shift+O`
  (bookmarks). It has *History* and *Bookmarks* tabs, search by title and URL, opening in
  the current or a new tab, deleting single entries and clearing history with a two-click
  confirmation. See [Library and themes](#library-and-themes).
- **Downloads** — the down-arrow button on the toolbar opens the download manager over the
  page: file name, progress bar, status (“Downloading…”, “Done”, “Error”) and an “Open
  folder” button (highlights the downloaded file in Explorer). “Clear finished” removes
  completed and failed downloads while active ones stay. Closes with `Esc` or the cross,
  supports dark and light themes. The list is stored in `downloads.json` (up to 500
  entries, newest first) and restored on the next launch; files themselves are saved by
  WebView2 to the Windows Downloads folder and downloads are not blocked.
- **Themes** — **Dark** (default), **Light** and **System** (follows Windows). Switched in
  the settings bar, saved to `settings.json` and applied immediately to the browser toolbar,
  start page, library, plugin manager and download manager. See [Themes](#themes).
- **Address bar** — understands full URLs (`https://…`), bare domains (`example.com`),
  `localhost` and IP addresses (opened over `http://`); anything else is sent to the selected
  search engine. Dangerous schemes such as `javascript:` are never executed and go to search.
- **Search** — **Google (Chrome)** by default, switchable to **DuckDuckGo** in the settings
  bar (gear button next to the address bar or clicking the search engine badge). The choice
  is saved to `settings.json` and applied immediately to open tabs and the start page.
- **Plugins** — page extensions (JavaScript + optional CSS): install from a ZIP archive or a
  folder, enable/disable, remove, create a sample plugin. Everything is managed from the
  plugin manager (puzzle button on the toolbar). See [Plugins](#plugins).
- **Fullscreen (`F11`)** — the browser chrome is hidden and the page fills the screen;
  pressing `F11` again restores the previous window state. Works from the toolbar, from a
  page and from the plugin manager.
- **Page zoom** — `Ctrl`+`+` / `Ctrl`+`-` (steps 50 % … 300 %), `Ctrl+0` to reset. Zoom is
  stored per tab; when it differs from 100 %, a zoom badge appears on the toolbar and
  clicking it resets zoom.
- **Navigation** — back / forward (`Alt+←` / `Alt+→`), reload (`F5`, `Ctrl+R`, button);
  back/forward buttons are disabled when there is no history.
- **New tab page** — fully local, works offline: search box for the selected engine, quick
  links and keyboard shortcut hints.
- **Frameless window** — drag the tab strip, double-click to maximize/restore, custom
  minimize/maximize/close buttons.
- **Pop-up windows** (`target="_blank"`, `window.open`) open in a new tab.
- **DevTools** — `F12` on the browser UI opens DevTools for the active tab; `F12` inside a
  page opens the built-in WebView2 DevTools.
- **Smooth UI** — short animations for tabs, the settings bar, plugin cards and notices,
  plus a page loading progress bar; all animations respect `prefers-reduced-motion`.
- **Privacy** — site favicons are fetched from the site itself (`/favicon.ico`), with no
  third-party services; history and bookmarks are stored locally and never sent anywhere.
- **Data** — cookies, cache and localStorage live in `%LOCALAPPDATA%\RustBrowser\WebView2`;
  settings live in `%LOCALAPPDATA%\RustBrowser\settings.json`, bookmarks in `bookmarks.json`,
  history in `history.json`, the session in `session.json` and downloads in `downloads.json`
  (same folder).

## Quick start

### Requirements

- **Windows 10 or Windows 11** (x64).
- **WebView2 Runtime** — preinstalled on Windows 11; on Windows 10 it ships with Microsoft
  Edge. If missing, install the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
- To build from source: **Rust 1.85+** (edition 2024; tested with `rustc 1.101`) and a
  linker — Visual Studio Build Tools (MSVC) or the GNU Rust toolchain + MinGW-w64.

### Ready-to-run build

1. Download `RustBrowser.exe` or `RustBrowser-windows-x64.zip` from the **Releases** page of
   this repository.
2. Run `RustBrowser.exe` — no installation required.
3. The executable is not code-signed, so Windows SmartScreen may warn you: click
   **"More info" → "Run anyway"**.

If no release has been published yet, build it yourself — it takes one command, see
[Building from source](#building-from-source).

## Library and themes

### History and bookmarks

![RustBrowser library: browsing history](docs/screenshots/library.png)

The library is opened by the clock button on the toolbar (it shows the last used tab) or by
keyboard shortcuts:

- `Ctrl+H` — library on the *History* tab;
- `Ctrl+Shift+O` — library on the *Bookmarks* tab.

Inside there are two tabs with counters, search by title and URL, and a list of entries.
History is grouped by day (Today, Yesterday, date). Entries open:

- a click on a row — in the current tab;
- `Ctrl`+click, `Shift`+click, middle mouse button or the "Open in new tab" button —
  in a new tab.

The trash button removes a single entry. "Clear history" wipes the whole history after
confirmation: the button has to be clicked twice (the confirmation lasts 3.5 seconds).
The library is closed with `Esc` or the cross button; the clock button on the toolbar closes
it on a second click. `F11`, `F5` and `F12` also work inside the library. The footer states
that history and bookmarks are never sent anywhere.

What is stored where (in `%LOCALAPPDATA%\RustBrowser`):

| File | Contents | Limits |
| --- | --- | --- |
| `history.json` | visited web pages: URL, title, time | up to 1000 entries; revisiting moves the entry to the top and updates its time and title |
| `bookmarks.json` | bookmarks: URL, title, time added | up to 2000 bookmarks; one bookmark per URL |
| `session.json` | tabs of the previous session, active tab, per-tab zoom | up to 30 tabs |
| `settings.json` | search engine, theme, plugin switch states | — |
| `downloads.json` | downloads: file name, URL, received/total bytes, status, path | up to 500 entries; newest first |

- Only web pages (`http://` and `https://`) are recorded in history, after loading finishes.
  The local new tab page is not recorded.
- The star in the address bar (or `Ctrl+D` on a page) adds the current web page to bookmarks;
  a second press removes it. The star is highlighted when the page is bookmarked; it is
  unavailable on the new tab page.
- Deleting in the library is irreversible; only clearing the whole history asks for
  confirmation.
- There is no private mode: history, bookmarks and the session are written to disk, just
  like settings.

### Session

When the window closes, the browser saves the open tabs (web URLs, zoom and the active tab)
to `session.json`. On the next launch they are restored; blank tabs come back as new tabs.
If nothing was saved, one new tab opens. Closed web tabs are not lost: the last 20 tabs
(with their URL and zoom) can be reopened with `Ctrl+Shift+T`; repeated presses reopen them
one by one, starting with the most recently closed one.

### Tab menu

Right-clicking a tab opens the native Windows menu:

- **Reload** — reload the page in that tab;
- **Duplicate** — open a copy of the tab (same URL and zoom);
- **Close tab** — close that tab;
- **Close other tabs** — keep only that tab (disabled when there is only one tab).

### Themes

The settings bar (gear button) lets you choose a theme:

- **Dark** — the default;
- **Light**;
- **System** — follows Windows (reads the `AppsUseLightTheme` value; falls back to dark if
  it cannot be read).

The theme is saved to `settings.json` (`theme`: `dark`, `light`, `system`) and applied
immediately to the browser toolbar, start page, library, plugin manager and download manager. "System" is
evaluated when selected and at browser startup: if you change the Windows theme while the
browser is running, restart RustBrowser or select "System" again.

![Settings: search engine and theme](docs/screenshots/settings.png)

![Light theme](docs/screenshots/light.png)

## Plugins

![RustBrowser plugin manager](docs/screenshots/plugins.png)

A plugin is a folder with a `plugin.json` manifest, a script and optional styles:

```text
hello/
├─ plugin.json
├─ content.js    script injected into every page and the start page
└─ content.css   optional styles
```

Example `plugin.json`:

```json
{
  "id": "hello",
  "name": "Sample: greeting",
  "version": "1.0.0",
  "description": "Shows a neat badge in the bottom-right corner of pages.",
  "script": "content.js",
  "styles": "content.css",
  "enabled": true
}
```

| Field | Required | Description |
| --- | --- | --- |
| `id` | yes | Unique identifier: ASCII letters, digits, `-`, `_`, `.` (up to 64 chars) |
| `name` | no | Display name in the manager; defaults to `id` |
| `version` | no | Version string (informational) |
| `description` | no | Description |
| `script` | yes | Relative path to the JS file inside the plugin folder |
| `styles` | no | Relative path to the CSS file |
| `enabled` | no | Whether the plugin is enabled by default (defaults to `true`) |

Minimal `hello/content.js`:

```js
document.documentElement.dataset.rustbrowserPlugin = 'hello';
```

### Installing plugins

1. Click the puzzle button on the browser toolbar to open the plugin manager.
2. **"Install from ZIP"** — choose an archive containing the plugin folder (or `plugin.json`
   at the archive root).
3. **"From folder"** — choose a folder with `plugin.json` (a parent folder containing exactly
   one plugin also works).
4. **"Create sample"** — creates and enables the demo plugin `hello`: a small
   "RustBrowser · plugin works" badge appears on pages.

Installed plugins are enabled immediately and applied to already open tabs (the tabs are
reloaded). The switch on a card enables/disables a plugin, and "Remove" deletes it (click
twice to confirm). Switch states are stored in `settings.json` (`plugin_states`) and take
precedence over `enabled` in `plugin.json`. Installing a plugin with an existing `id`
replaces the old version.

Plugins are stored in `%LOCALAPPDATA%\RustBrowser\plugins\<id>\`. You can open that folder
from the manager, drop a plugin in manually and press "Reload list".

### How it works and limitations

- Enabled plugin code is injected into every page and the start page via the WebView2
  initialization script. Each plugin is wrapped in an IIFE and `try/catch` so that its errors
  cannot break the page or other plugins. Styles are added as a `<style>` element with a
  `data-rustbrowser-plugin="<id>"` attribute.
- `plugin.json` may contain a UTF-8 BOM (as saved by Windows Notepad).
- Paths in `script`/`styles` must be relative (no `..`, no absolute paths). Limits: 512 KB
  per file, 5 MB / 100 files per plugin, 50 MB per ZIP archive. ZIP archives are extracted
  with the system `tar.exe` from Windows 10/11.
- **Security**: a plugin runs in the page context with the page's privileges and has no
  isolation — install only plugins you trust. These are not full Chrome extensions: there
  are no background pages, options pages or isolation.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close active tab |
| `Ctrl+Shift+T` | Reopen the last closed tab (up to 20) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+1…8`, `Ctrl+9` | Select tab by number / last tab |
| `Ctrl+L` | Focus the address bar |
| `Ctrl+D` | Add / remove the current page from bookmarks |
| `Ctrl+H` | Library: history |
| `Ctrl+Shift+O` | Library: bookmarks |
| `Ctrl+R`, `F5` | Reload page |
| `Alt+←` / `Alt+→` | Back / forward |
| `F11` | Toggle fullscreen |
| `Ctrl`+`+` / `Ctrl`+`-` | Zoom in / out |
| `Ctrl+0` | Reset zoom to 100 % |
| `F12` | DevTools |
| `Esc` in the address bar | Restore the current URL |
| `Esc` in the settings bar | Close settings |
| `Esc` in the library | Close the library |
| `Esc` in the plugin manager | Close the manager |
| `Esc` in the download manager | Close the download manager |

## Building from source

You need Rust 1.85+ and the WebView2 Runtime (see [Requirements](#requirements)).

```powershell
git clone https://github.com/onkness0-hub/RustBrowser.git
cd RustBrowser

.\build.ps1 -Test          # unit tests for browser logic (tabs, URL, plugins, zoom, settings, history, bookmarks, session, downloads)
.\build.ps1 -Release -Run  # release build, copy exe to the project root and launch
```

The project repository is [github.com/onkness0-hub/RustBrowser](https://github.com/onkness0-hub/RustBrowser).

`build.ps1` picks the linker automatically: MSVC if Visual Studio Build Tools are installed,
otherwise the GNU Rust toolchain + MinGW-w64. After building, the fresh `RustBrowser.exe` is
copied to the project root.

If PowerShell blocks local scripts:

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Release -Run
```

Without Visual Studio Build Tools, install the GNU toolchain and WinLibs once:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
winget install BrechtSanders.WinLibs.POSIX.UCRT
```

In that case `build.ps1` builds into `%LOCALAPPDATA%\RustBrowser-target` to work around the
MinGW linker failing on non-ASCII characters in the project path.

Plain cargo commands also work when MSVC is configured:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo run --release
cargo build --release     # exe in target\release\RustBrowser.exe
```

## Project layout

```text
RustBrowser/
├─ .github/                 CI, release workflow, Dependabot, issue/PR templates
├─ assets/
│  ├─ chrome.html / chrome.css / chrome.js   browser UI (toolbar, settings, plugins, zoom)
│  ├─ library.html                           library: history and bookmarks (HTML/CSS/JS in one file)
│  ├─ plugins.html                           plugin manager (HTML/CSS/JS in one file)
│  ├─ downloads.html                         download manager (HTML/CSS/JS in one file)
│  ├─ newtab.html                            local start page
│  └─ content.js                             injected page keyboard shortcuts
├─ docs/screenshots/         README screenshots
├─ src/
│  ├─ main.rs                tao event loop, window, WebView2 tabs, IPC, commands,
│  │                         library, plugin and download manager overlays, history,
│  │                         bookmarks, session, themes, fullscreen, settings,
│  │                         WebView2 download events
│  ├─ tabs.rs                pure tab state (TabStore), closed-tab stack and zoom + tests
│  ├─ bookmarks.rs           bookmarks: limit, per-URL dedup, JSON + tests
│  ├─ history.rs             browsing history: limit, entry refresh, JSON + tests
│  ├─ downloads.rs           download list: limit, progress, statuses, JSON + tests
│  ├─ session.rs             session save and restore + tests
│  ├─ storage.rs             JSON data file reading and writing
│  ├─ menu.rs                native Win32 tab context menu + tests
│  ├─ theme.rs               dark/light/system theme and Windows theme lookup + tests
│  ├─ url.rs                 address bar input parsing, Google/DuckDuckGo engines + tests
│  ├─ zoom.rs                zoom steps and rounding + tests
│  ├─ plugins.rs             plugin.json parsing, path validation, init script builder,
│  │                         install from folder/ZIP, removal, sample plugin + tests
│  ├─ dialog.rs              native file/folder pickers (Win32)
│  └─ icon.rs                procedural 64×64 app icon, drawn in code
├─ build.ps1                 build/run/test script with MSVC/GNU auto-detection
├─ Cargo.toml / Cargo.lock   dependencies and package metadata (version 1.1.0, MIT)
├─ README.md / README.en.md  documentation in Russian and English
├─ CHANGELOG.md              change history
├─ CONTRIBUTING.md           how to contribute
├─ CODE_OF_CONDUCT.md        code of conduct
├─ SECURITY.md               security policy
└─ LICENSE                   MIT license
```

- `tao` creates the single window; `wry` creates several child WebViews inside it: one for
  the browser UI (84 logical px tall), one per tab (the area below the toolbar), and an
  overlay on demand above the content area — the library (history and bookmarks), the
  plugin manager or the download manager. Inactive tabs are hidden (`set_visible(false)`) but kept alive, so their
  history and page state survive tab switches. In fullscreen the browser chrome is hidden
  and the active tab fills the window.
- UI and Rust talk over IPC: JS calls `window.ipc.postMessage(JSON.stringify(...))`, and Rust
  pushes a state snapshot (`tabs`, `active`, `canGoBack`, `canGoForward`, `loading`,
  `isNewTab`, `maximized`, `fullscreen`, `searchEngine`, `zoom`, `pluginsActive`,
  `pluginsTotal`, `pluginsOpen`, `libraryOpen`, `downloadsOpen`, `bookmarked`, `theme`,
  `light`) via `window.__rustBrowserState(...)`. The plugin manager receives its own snapshot
  via `window.__rustBrowserPluginsState(...)`, the library via `window.__rbLibraryState(...)`
  (tab, bookmarks, history, whether the light theme is active), and the download manager via
  `window.__rbDownloadsState(...)` (download list and whether the light theme is active).
- Settings are stored in `%LOCALAPPDATA%\RustBrowser\settings.json` (`search_engine`:
  `"google"` or `"duckduckgo"`, `theme`: `"dark"`, `"light"` or `"system"`, and
  `plugin_states`: per-plugin `id` → enabled). Missing or corrupted files fall back to
  defaults: Google, the dark theme and `enabled` from `plugin.json`. The start page receives
  the selected engine via `window.__rustBrowserSetSearch(...)`, the active search engine via
  `window.__rustBrowserSetEngine(...)`, and the theme via `window.__rustBrowserSetTheme(...)`;
  the library, plugin manager and download manager receive the theme on creation and through
  their snapshots.
- History (`history.json`), bookmarks (`bookmarks.json`), the session (`session.json`) and
  the download list (`downloads.json`) live next to `settings.json` in
  `%LOCALAPPDATA%\RustBrowser`. A missing or corrupted file is treated as empty and recreated.
- WebView2 download events (`DownloadStarting`, progress and state changes) are handled
  directly through `webview2-com`/`windows-core`; files are saved by WebView2 itself, the
  browser never blocks them and only keeps the list.
- The window and taskbar icon is drawn procedurally in `src/icon.rs`; there are no external
  image assets.
- Tab, URL, zoom, plugin, settings, bookmark, history, download, session, theme and tab
  menu logic is independent of the GUI and covered by unit tests.

## Testing and CI

The project has **91 unit tests** (tabs, closed-tab stack, URL and search, zoom, plugins,
settings, bookmarks, history, downloads, session, theme, tab menu):

```powershell
.\build.ps1 -Test
# or
cargo test --locked
```

Two GitHub Actions workflows are included:

- **CI** (`.github/workflows/ci.yml`) — on pushes to `main`, pull requests and manually:
  `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`,
  `cargo test --all-targets --locked` and a release build uploaded as an artifact.
- **Release** (`.github/workflows/release.yml`) — on `v*` tags: checks, release build,
  `RustBrowser-windows-x64.zip` packaging (exe + license + docs), `SHA256SUMS.txt` checksum
  and publishing a GitHub Release.

## Releases

1. Bump the version in `Cargo.toml` and `CHANGELOG.md`.
2. Commit the changes and push a tag:

   ```powershell
   git tag v1.1.0
   git push origin v1.1.0
   ```

3. The **Release** workflow builds the project and publishes a GitHub Release with
   `RustBrowser.exe`, `RustBrowser-windows-x64.zip` and `SHA256SUMS.txt` attached.

## Roadmap

- [x] Bookmarks and browsing history
- [x] Session restore after restart
- [x] Dark, light and system themes
- [x] Download manager
- [ ] Private mode
- [ ] Plugin isolation, background scripts and plugin UI
- [ ] Linux and macOS builds

## Contributing

Bug reports, ideas, documentation improvements and pull requests are welcome.
Please read [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)
first:

- bugs and feature ideas — through the issue templates;
- vulnerabilities — privately, see [SECURITY.md](SECURITY.md);
- formatting, Clippy and tests are required for every PR — CI checks them automatically.

## Security

Responsible disclosure and the security model are described in [SECURITY.md](SECURITY.md).
In short: report vulnerabilities privately via GitHub Security Advisories, never in public
issues. Remember that plugins run with the privileges of the pages they are injected into —
install only plugins you trust.

## License

RustBrowser is **open-source software** licensed under the [MIT License](LICENSE). All source
code is available in this repository; every source file carries an
`SPDX-License-Identifier: MIT` header, and the browser UI displays "Open Source · MIT".

You are free to use, study, modify and distribute RustBrowser — including commercial use
and closed-source forks — provided the copyright notice and license text are preserved.

Third-party dependencies: [`tao`](https://crates.io/crates/tao),
[`wry`](https://crates.io/crates/wry), [`serde`](https://crates.io/crates/serde),
[`serde_json`](https://crates.io/crates/serde_json), [`url`](https://crates.io/crates/url),
[`webview2-com`](https://crates.io/crates/webview2-com) and
[`windows-core`](https://crates.io/crates/windows-core) (Windows only), plus the system
**Microsoft Edge WebView2** runtime. Exact versions are pinned in
[`Cargo.lock`](Cargo.lock).

---

<p align="center">Made with Rust and ❤️ for Windows</p>
