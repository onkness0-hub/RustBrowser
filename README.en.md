<!-- SPDX-License-Identifier: MIT -->

# RustBrowser

**A lightweight Windows browser built with Rust and WebView2: tabs, plugins, fullscreen mode and zoom.**

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform: Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6?logo=windows&logoColor=white)](#requirements)
[![Version: 1.0.0](https://img.shields.io/badge/version-1.0.0-brightgreen)](CHANGELOG.md)
[![Open Source](https://img.shields.io/badge/Open%20Source-%E2%9D%A4-red)](#license)

[Русский](README.md) · **English**

![RustBrowser main window](docs/screenshots/main.png)

RustBrowser is an open-source browser for Windows 10/11 written in **Rust** and powered by
the system **Microsoft Edge WebView2** runtime. The window is created with
[`tao`](https://crates.io/crates/tao), web content is rendered with
[`wry`](https://crates.io/crates/wry), and the entire browser UI (tabs, address bar, window
controls, settings, plugin manager) is written in HTML/CSS/JS and embedded straight into the
executable. No external resources, no installer: a single exe, MIT license, open source.

## Contents

- [Features](#features)
- [Quick start](#quick-start)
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
  tab opens a fresh new tab.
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
  third-party services, so browsing history never leaks to them.
- **Data** — cookies, cache and localStorage live in `%LOCALAPPDATA%\RustBrowser\WebView2`;
  settings are stored in `%LOCALAPPDATA%\RustBrowser\settings.json`.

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
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+1…8`, `Ctrl+9` | Select tab by number / last tab |
| `Ctrl+L` | Focus the address bar |
| `Ctrl+R`, `F5` | Reload page |
| `Alt+←` / `Alt+→` | Back / forward |
| `F11` | Toggle fullscreen |
| `Ctrl`+`+` / `Ctrl`+`-` | Zoom in / out |
| `Ctrl+0` | Reset zoom to 100 % |
| `F12` | DevTools |
| `Esc` in the address bar | Restore the current URL |
| `Esc` in the settings bar | Close settings |
| `Esc` in the plugin manager | Close the manager |

## Building from source

You need Rust 1.85+ and the WebView2 Runtime (see [Requirements](#requirements)).

```powershell
git clone https://github.com/<owner>/RustBrowser.git
cd RustBrowser

.\build.ps1 -Test          # unit tests for browser logic (tabs, URL, plugins, zoom, settings)
.\build.ps1 -Release -Run  # release build, copy exe to the project root and launch
```

`<owner>` is the repository owner (your GitHub account or whoever owns the fork).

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
│  ├─ plugins.html                           plugin manager (HTML/CSS/JS in one file)
│  ├─ newtab.html                            local start page
│  └─ content.js                             injected page keyboard shortcuts
├─ docs/screenshots/         README screenshots
├─ src/
│  ├─ main.rs                tao event loop, window, WebView2 tabs, IPC, commands,
│  │                         plugin manager overlay, fullscreen, settings
│  ├─ tabs.rs                pure tab state (TabStore) and zoom + tests
│  ├─ url.rs                 address bar input parsing, Google/DuckDuckGo engines + tests
│  ├─ zoom.rs                zoom steps and rounding + tests
│  ├─ plugins.rs             plugin.json parsing, path validation, init script builder,
│  │                         install from folder/ZIP, removal, sample plugin + tests
│  ├─ dialog.rs              native file/folder pickers (Win32)
│  └─ icon.rs                procedural 64×64 app icon, drawn in code
├─ build.ps1                 build/run/test script with MSVC/GNU auto-detection
├─ Cargo.toml / Cargo.lock   dependencies and package metadata (version 1.0.0, MIT)
├─ README.md / README.en.md  documentation in Russian and English
├─ CHANGELOG.md              change history
├─ CONTRIBUTING.md           how to contribute
├─ CODE_OF_CONDUCT.md        code of conduct
├─ SECURITY.md               security policy
└─ LICENSE                   MIT license
```

- `tao` creates the single window; `wry` creates several child WebViews inside it: one for
  the browser UI (84 logical px tall), one per tab (the area below the toolbar), and the
  plugin manager overlay on demand. Inactive tabs are hidden (`set_visible(false)`) but kept
  alive, so their history and page state survive tab switches. In fullscreen the browser
  chrome is hidden and the active tab fills the window.
- UI and Rust talk over IPC: JS calls `window.ipc.postMessage(JSON.stringify(...))`, and Rust
  pushes a state snapshot (`tabs`, `active`, `canGoBack`, `loading`, `maximized`, `fullscreen`,
  `searchEngine`, `zoom`, `pluginsActive`, `pluginsTotal`, `pluginsOpen`) via
  `window.__rustBrowserState(...)`. The plugin manager receives its own snapshot via
  `window.__rustBrowserPluginsState(...)`.
- Settings are stored in `%LOCALAPPDATA%\RustBrowser\settings.json` (`search_engine`:
  `"google"` or `"duckduckgo"`, and `plugin_states`: per-plugin `id` → enabled). Missing or
  corrupted files fall back to defaults: Google and `enabled` from `plugin.json`. The start
  page receives the selected engine via `window.__rustBrowserSetSearch(...)`.
- The window and taskbar icon is drawn procedurally in `src/icon.rs`; there are no external
  image assets.
- Tab, URL, zoom, plugin and settings logic is independent of the GUI and covered by unit
  tests.

## Testing and CI

The project has **52 unit tests**:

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
   git tag v1.0.0
   git push origin v1.0.0
   ```

3. The **Release** workflow builds the project and publishes a GitHub Release with
   `RustBrowser.exe`, `RustBrowser-windows-x64.zip` and `SHA256SUMS.txt` attached.

## Roadmap

- [ ] Bookmarks and browsing history
- [ ] Download manager
- [ ] Private mode
- [ ] Session restore after restart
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
plus the system **Microsoft Edge WebView2** runtime. Exact versions are pinned in
[`Cargo.lock`](Cargo.lock).

---

<p align="center">Made with Rust and ❤️ for Windows</p>
