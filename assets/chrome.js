// SPDX-License-Identifier: MIT

(() => {
  'use strict';

  const NEW_TAB_TITLE = 'Новая вкладка';

  const SVG = {
    close: '<svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"></path></svg>',
    duckduckgo: '<svg viewBox="0 0 96 96" aria-hidden="true"><circle cx="52" cy="42" r="24" fill="#f6c344"></circle><path d="M48 20c-1-7 5-12 12-11-3 3-3 7-1 11z" fill="#f6c344"></path><path d="M32 42c-10-2-20-3-25 2-2 2 0 5 4 5 8 1 16 0 23-2z" fill="#de5833"></path><circle cx="54" cy="36" r="4.2" fill="#1a1d24"></circle><circle cx="55.4" cy="34.6" r="1.3" fill="#fff"></circle></svg>',
    google: '<svg viewBox="0 0 48 48" aria-hidden="true"><path fill="#FFC107" d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.9 1.2 8 3.1l5.7-5.7C34.1 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z"></path><path fill="#FF3D00" d="M6.3 14.7l6.6 4.8C14.7 15.1 18.9 12 24 12c3.1 0 5.9 1.2 8 3.1l5.7-5.7C34.1 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z"></path><path fill="#4CAF50" d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-7.9l-6.5 5C9.5 39.6 16.2 44 24 44z"></path><path fill="#1976D2" d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 40.2 44 35 44 24c0-1.3-.1-2.4-.4-3.5z"></path></svg>',
    lock: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="4" y="11" width="16" height="10" rx="2"></rect><path d="M8 11V7a4 4 0 0 1 8 0v4"></path></svg>',
    globe: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="12" cy="12" r="9"></circle><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"></path></svg>',
    search: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="11" cy="11" r="7"></circle><path d="M20 20l-4-4"></path></svg>'
  };

  const $ = (id) => document.getElementById(id);

  const send = (msg) => {
    try {
      window.ipc.postMessage(JSON.stringify(msg));
    } catch (_) {
      // Мост ещё не готов — команда потеряется, это безопасно.
    }
  };

  const tabsEl = $('tabs');
  const tabstrip = $('tabstrip');
  const address = $('address');
  const omnibox = $('omnibox');
  const security = $('security');
  const backBtn = $('back');
  const forwardBtn = $('forward');
  const reloadBtn = $('reload');
  const winMax = $('win-max');
  const addressInput = address;
  const brand = $('brand');
  const brandIcon = $('brand-icon');
  const brandText = $('brand-text');
  const settingsBtn = $('settings-btn');
  const pluginsBtn = $('plugins-btn');
  const pluginsCount = $('plugins-count');
  const downloadsBtn = $('downloads-btn');
  const libraryBtn = $('library-btn');
  const bookmarkBtn = $('bookmark-btn');
  const zoomBadge = $('zoom-badge');
  const settingsBar = $('settings-bar');
  const settingsDone = $('settings-done');
  const engineInputs = Array.from(document.querySelectorAll('input[name="search-engine"]'));
  const engineOptions = Array.from(document.querySelectorAll('.engine-option'));
  const themeInputs = Array.from(document.querySelectorAll('input[name="theme"]'));
  const themeOptions = Array.from(document.querySelectorAll('.theme-option'));

  const ENGINES = {
    google: {
      id: 'google',
      label: 'Chrome (Google)',
      short: 'Google',
      searchTitle: 'Поиск в Google (Chrome)',
      placeholder: 'Поиск в Google или адрес сайта',
      icon: SVG.google
    },
    duckduckgo: {
      id: 'duckduckgo',
      label: 'DuckDuckGo',
      short: 'DuckDuckGo',
      searchTitle: 'Поиск в DuckDuckGo',
      placeholder: 'Поиск в DuckDuckGo или адрес сайта',
      icon: SVG.duckduckgo
    }
  };

  const tabEls = new Map();
  let state = {
    type: 'state',
    active: null,
    tabs: [],
    maximized: false,
    fullscreen: false,
    searchEngine: 'google',
    zoom: 1,
    pluginsActive: 0,
    pluginsTotal: 0,
    pluginsOpen: false,
    libraryOpen: false,
    downloadsOpen: false,
    bookmarked: false,
    theme: 'dark',
    light: false
  };
  let lastActive = null;
  let lastEngine = null;
  let settingsOpen = false;
  let keepOnBlur = false;
  let justFocused = false;
  let securityKind = '';

  function engineInfo() {
    return ENGINES[state.searchEngine] || ENGINES.google;
  }

  function hostOf(url) {
    try {
      return new URL(url).hostname;
    } catch (_) {
      return '';
    }
  }

  // Иконка сайта берётся прямо с его origin, без сторонних сервисов:
  // так история посещений не утекает внешним сайтам.
  function faviconUrl(url) {
    try {
      const parsed = new URL(url);
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
        return '';
      }
      return parsed.origin + '/favicon.ico';
    } catch (_) {
      return '';
    }
  }

  function colorFor(text) {
    let hash = 0;
    for (let i = 0; i < text.length; i++) {
      hash = (hash * 31 + text.charCodeAt(i)) | 0;
    }
    const hue = Math.abs(hash) % 360;
    return 'hsl(' + hue + ' 52% 42%)';
  }

  function letterFor(tab) {
    const source = (tab.title || '').trim() || hostOf(tab.url) || '?';
    return source.charAt(0).toUpperCase();
  }

  function setFavicon(t, tab) {
    const host = tab.isNewTab ? '' : hostOf(tab.url);
    const engine = engineInfo();
    const key = tab.isNewTab ? '@engine:' + engine.id : (host ? 'h:' + host : '@blank');

    if (t.favKey === key) {
      if (t.favMode === 'letter') {
        t.fallback.textContent = letterFor(tab);
        t.fallback.style.background = colorFor((tab.title || '').trim() || host || '?');
      }
      return;
    }

    t.favKey = key;
    t.img.hidden = true;
    t.fallback.hidden = true;
    t.fallback.innerHTML = '';
    t.fallback.style.background = '';
    t.fallback.classList.remove('engine');

    if (key.startsWith('@engine:')) {
      t.favMode = 'engine';
      t.fallback.innerHTML = engine.icon;
      t.fallback.classList.add('engine');
      t.fallback.hidden = false;
    } else if (key === '@blank') {
      t.favMode = 'letter';
      t.fallback.textContent = letterFor(tab);
      t.fallback.style.background = colorFor((tab.title || '?').trim() || '?');
      t.fallback.hidden = false;
    } else {
      const src = faviconUrl(tab.url);
      if (!src) {
        t.favMode = 'letter';
        t.fallback.textContent = letterFor(tab);
        t.fallback.style.background = colorFor((tab.title || host || '?').trim() || '?');
        t.fallback.hidden = false;
        return;
      }
      t.favMode = 'img';
      t.img.src = src;
      t.img.hidden = false;
    }
  }

  function createTabEl(id) {
    const root = document.createElement('div');
    root.className = 'tab';
    root.dataset.id = String(id);
    root.setAttribute('role', 'tab');

    const favWrap = document.createElement('span');
    favWrap.className = 'tab-favwrap';

    const img = document.createElement('img');
    img.className = 'tab-favicon';
    img.alt = '';
    img.draggable = false;
    img.referrerPolicy = 'no-referrer';
    img.hidden = true;

    const fallback = document.createElement('span');
    fallback.className = 'tab-fallback';
    fallback.hidden = true;

    const spinner = document.createElement('span');
    spinner.className = 'tab-spinner';

    favWrap.append(img, fallback, spinner);

    const titleEl = document.createElement('span');
    titleEl.className = 'tab-title';

    const closeBtn = document.createElement('button');
    closeBtn.className = 'tab-close';
    closeBtn.type = 'button';
    closeBtn.title = 'Закрыть вкладку';
    closeBtn.setAttribute('aria-label', 'Закрыть вкладку');
    closeBtn.innerHTML = SVG.close;

    root.append(favWrap, titleEl, closeBtn);

    const t = {
      id,
      root,
      img,
      fallback,
      titleEl,
      closeBtn,
      favKey: null,
      favMode: null,
      lastTitle: null
    };

    img.addEventListener('error', () => {
      if (t.favMode !== 'img') {
        return;
      }
      t.favMode = 'letter';
      t.img.hidden = true;
      const current = state.tabs.find((x) => x.id === t.id);
      const letter = current ? letterFor(current) : '?';
      t.fallback.textContent = letter;
      t.fallback.style.background = colorFor(letter);
      t.fallback.hidden = false;
    });

    root.addEventListener('mousedown', (e) => {
      if (e.button === 0 && !e.target.closest('.tab-close')) {
        send({ cmd: 'activate_tab', id });
      } else if (e.button === 1) {
        e.preventDefault();
      }
    });

    root.addEventListener('auxclick', (e) => {
      if (e.button === 1) {
        e.preventDefault();
        send({ cmd: 'close_tab', id });
      }
    });

    root.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      send({ cmd: 'tab_menu', id });
    });

    closeBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      send({ cmd: 'close_tab', id });
    });

    return t;
  }

  function updateTabEl(t, tab, isActive) {
    t.root.classList.toggle('active', isActive);
    t.root.classList.toggle('loading', !!tab.loading);
    t.root.setAttribute('aria-selected', isActive ? 'true' : 'false');
    const title = (tab.title || '').trim() || NEW_TAB_TITLE;
    if (t.lastTitle !== title) {
      t.titleEl.textContent = title;
      t.root.title = title;
      t.lastTitle = title;
    }
    setFavicon(t, tab);
  }

  function currentTab() {
    return state.tabs.find((t) => t.id === state.active) || null;
  }

  function currentUrl() {
    const tab = currentTab();
    return tab && !tab.isNewTab ? tab.url : '';
  }

  function setAddress(url) {
    if (address.value !== url) {
      address.value = url;
    }
  }

  function updateSecurity(tab) {
    const engine = engineInfo();
    let kind = 'search';
    let html = engine.icon;
    let title = engine.searchTitle;

    if (tab && !tab.isNewTab) {
      if (tab.url.indexOf('https://') === 0) {
        kind = 'lock';
        html = SVG.lock;
        title = 'Защищённое соединение (HTTPS)';
      } else if (tab.url.indexOf('file://') === 0) {
        kind = 'globe';
        html = SVG.globe;
        title = 'Локальный файл';
      } else {
        kind = 'globe';
        html = SVG.globe;
        title = 'Соединение без HTTPS';
      }
    }

    if (securityKind !== kind) {
      securityKind = kind;
      security.innerHTML = html;
    }
    security.title = title;
    omnibox.dataset.secure = kind === 'lock' ? 'yes' : (kind === 'globe' ? 'no' : 'none');
  }

  function render(next) {
    if (next && next.type === 'state') {
      state = next;
    }

    if (state.fullscreen && settingsOpen) {
      closeSettings(false);
    }

    const activeChanged = state.active !== lastActive;
    if (activeChanged && settingsOpen) {
      closeSettings(false);
    }
    if ((state.pluginsOpen || state.libraryOpen || state.downloadsOpen) && settingsOpen) {
      closeSettings(false);
    }
    updateEngine();
    applyTheme();
    const activeTab = currentTab();

    for (const [id, t] of tabEls) {
      if (!state.tabs.some((x) => x.id === id)) {
        t.root.remove();
        tabEls.delete(id);
      }
    }

    state.tabs.forEach((tab, index) => {
      let t = tabEls.get(tab.id);
      if (!t) {
        t = createTabEl(tab.id);
        tabEls.set(tab.id, t);
      }
      const ref = tabsEl.children[index] || null;
      if (t.root !== ref) {
        tabsEl.insertBefore(t.root, ref);
      }
      updateTabEl(t, tab, tab.id === state.active);
    });

    backBtn.disabled = !activeTab || !activeTab.canGoBack;
    forwardBtn.disabled = !activeTab || !activeTab.canGoForward;
    const loading = !!(activeTab && activeTab.loading);
    reloadBtn.classList.toggle('spin', loading);
    reloadBtn.title = loading ? 'Загрузка…' : 'Обновить (F5)';
    document.body.classList.toggle('loading', loading);

    const url = activeTab && !activeTab.isNewTab ? activeTab.url : '';
    if (activeChanged) {
      setAddress(url);
      if (document.activeElement === addressInput) {
        addressInput.select();
      }
    } else if (document.activeElement !== addressInput) {
      setAddress(url);
    }

    updateSecurity(activeTab);

    const bookmarkable = !!activeTab && !activeTab.isNewTab && /^(https?|file):/i.test(activeTab.url || '');
    const bookmarked = bookmarkable && !!state.bookmarked;
    bookmarkBtn.disabled = !bookmarkable;
    bookmarkBtn.classList.toggle('active', bookmarked);
    bookmarkBtn.setAttribute('aria-pressed', bookmarked ? 'true' : 'false');
    bookmarkBtn.title = bookmarked ? 'Убрать из закладок (Ctrl+D)' : 'Добавить в закладки (Ctrl+D)';
    bookmarkBtn.setAttribute('aria-label', bookmarkBtn.title);

    document.body.classList.toggle('maximized', !!state.maximized);
    winMax.title = state.maximized ? 'Восстановить' : 'Развернуть';
    winMax.setAttribute('aria-label', winMax.title);

    const pluginsOpen = !!state.pluginsOpen;
    const pluginsActive = Number(state.pluginsActive) || 0;
    const pluginsTotal = Number(state.pluginsTotal) || 0;
    pluginsBtn.classList.toggle('active', pluginsOpen);
    pluginsBtn.setAttribute('aria-pressed', pluginsOpen ? 'true' : 'false');
    pluginsBtn.title = pluginsTotal > 0
      ? 'Плагины — включено ' + pluginsActive + ' из ' + pluginsTotal
      : 'Плагины';
    pluginsBtn.setAttribute('aria-label', pluginsBtn.title);
    pluginsCount.hidden = pluginsActive <= 0;
    pluginsCount.textContent = pluginsActive > 9 ? '9+' : String(pluginsActive);

    const libraryOpen = !!state.libraryOpen;
    libraryBtn.classList.toggle('active', libraryOpen);
    libraryBtn.setAttribute('aria-pressed', libraryOpen ? 'true' : 'false');

    const downloadsOpen = !!state.downloadsOpen;
    downloadsBtn.classList.toggle('active', downloadsOpen);
    downloadsBtn.setAttribute('aria-pressed', downloadsOpen ? 'true' : 'false');

    const zoom = typeof state.zoom === 'number' && isFinite(state.zoom) ? state.zoom : 1;
    const percent = Math.round(zoom * 100);
    zoomBadge.hidden = Math.abs(zoom - 1) < 0.005;
    zoomBadge.textContent = percent + '%';
    zoomBadge.title = 'Масштаб ' + percent + '% — нажмите, чтобы сбросить (Ctrl+0)';
    zoomBadge.setAttribute('aria-label', zoomBadge.title);

    lastActive = state.active;
  }

  function applyTheme() {
    const light = !!state.light;
    document.documentElement.dataset.theme = light ? 'light' : 'dark';
    const theme = state.theme === 'light' || state.theme === 'system' ? state.theme : 'dark';
    themeInputs.forEach((input) => {
      input.checked = input.value === theme;
    });
    themeOptions.forEach((option) => {
      option.classList.toggle('checked', option.dataset.theme === theme);
    });
  }

  function updateEngine() {
    const engine = engineInfo();
    if (lastEngine === engine.id) {
      return;
    }
    lastEngine = engine.id;
    addressInput.placeholder = engine.placeholder;
    brandIcon.innerHTML = engine.icon;
    brandText.textContent = engine.short;
    brand.title = 'Поиск: ' + engine.label + ' — настроить';
    settingsBtn.title = 'Поиск и тема — поиск: ' + engine.label;
    engineInputs.forEach((input) => {
      input.checked = input.value === engine.id;
    });
    engineOptions.forEach((option) => {
      option.classList.toggle('checked', option.dataset.engine === engine.id);
    });
  }

  function focusAddress() {
    addressInput.focus();
    addressInput.select();
  }

  function openSettings() {
    if (settingsOpen) {
      return;
    }
    if (state.pluginsOpen) {
      send({ cmd: 'close_plugins' });
    }
    if (state.libraryOpen) {
      send({ cmd: 'close_library' });
    }
    if (state.downloadsOpen) {
      send({ cmd: 'downloads_close' });
    }
    settingsOpen = true;
    settingsBar.hidden = false;
    document.body.classList.add('settings-open');
    settingsBtn.setAttribute('aria-expanded', 'true');
    const checked = engineInputs.find((input) => input.checked) || settingsDone;
    checked.focus();
  }

  function closeSettings(notify) {
    if (!settingsOpen) {
      return;
    }
    settingsOpen = false;
    settingsBar.hidden = true;
    document.body.classList.remove('settings-open');
    settingsBtn.setAttribute('aria-expanded', 'false');
    if (notify !== false) {
      send({ cmd: 'settings_closed' });
    }
  }

  window.__rustBrowserState = (next) => render(next);
  window.__rustBrowserFocusAddress = () => focusAddress();

  // ----- адресная строка -----

  addressInput.addEventListener('focus', () => {
    justFocused = true;
    addressInput.select();
    setTimeout(() => {
      justFocused = false;
    }, 0);
  });

  addressInput.addEventListener('mouseup', (e) => {
    if (justFocused) {
      e.preventDefault();
    }
  });

  addressInput.addEventListener('blur', () => {
    if (keepOnBlur) {
      keepOnBlur = false;
      return;
    }
    setAddress(currentUrl());
  });

  addressInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      const value = addressInput.value.trim();
      if (value) {
        keepOnBlur = true;
        addressInput.blur();
        send({ cmd: 'navigate', input: value });
      } else {
        addressInput.blur();
      }
    } else if (e.key === 'Escape') {
      e.preventDefault();
      keepOnBlur = false;
      addressInput.blur();
    }
  });

  // ----- кнопки -----

  $('new-tab').addEventListener('click', () => send({ cmd: 'new_tab' }));
  backBtn.addEventListener('click', () => send({ cmd: 'back' }));
  forwardBtn.addEventListener('click', () => send({ cmd: 'forward' }));
  reloadBtn.addEventListener('click', () => send({ cmd: 'reload' }));
  $('win-min').addEventListener('click', () => send({ cmd: 'window', action: 'minimize' }));
  winMax.addEventListener('click', () => send({ cmd: 'window', action: 'maximize' }));
  $('win-close').addEventListener('click', () => send({ cmd: 'window', action: 'close' }));
  zoomBadge.addEventListener('click', () => send({ cmd: 'reset_zoom' }));
  pluginsBtn.addEventListener('click', () => {
    if (settingsOpen) {
      closeSettings(false);
    }
    send({ cmd: state.pluginsOpen ? 'close_plugins' : 'open_plugins' });
  });
  libraryBtn.addEventListener('click', () => {
    if (settingsOpen) {
      closeSettings(false);
    }
    send({ cmd: state.libraryOpen ? 'close_library' : 'open_library' });
  });
  downloadsBtn.addEventListener('click', () => {
    if (settingsOpen) {
      closeSettings(false);
    }
    send({ cmd: state.downloadsOpen ? 'downloads_close' : 'downloads_open' });
  });
  bookmarkBtn.addEventListener('mousedown', (e) => e.preventDefault());
  bookmarkBtn.addEventListener('click', () => {
    if (!bookmarkBtn.disabled) {
      send({ cmd: 'toggle_bookmark' });
    }
  });

  // ----- настройки поисковой системы -----

  settingsBtn.addEventListener('click', () => {
    if (settingsOpen) {
      closeSettings();
    } else {
      openSettings();
    }
  });
  brand.addEventListener('click', openSettings);
  settingsDone.addEventListener('click', () => closeSettings());
  engineInputs.forEach((input) => {
    input.addEventListener('change', () => {
      if (input.checked) {
        send({ cmd: 'set_search_engine', engine: input.value });
      }
    });
  });
  themeInputs.forEach((input) => {
    input.addEventListener('change', () => {
      if (input.checked) {
        send({ cmd: 'set_theme', theme: input.value });
      }
    });
  });

  // ----- перетаскивание окна за свободную часть полосы вкладок -----

  tabstrip.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || e.target.closest('.tab, button, input')) {
      return;
    }
    if (e.detail === 2) {
      send({ cmd: 'window', action: 'toggle_maximize' });
      return;
    }
    const startX = e.screenX;
    const startY = e.screenY;

    const cleanup = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', cleanup);
    };
    const onMove = (ev) => {
      if ((ev.buttons & 1) === 0) {
        cleanup();
        return;
      }
      if (Math.abs(ev.screenX - startX) + Math.abs(ev.screenY - startY) < 4) {
        return;
      }
      cleanup();
      send({ cmd: 'window', action: 'drag' });
    };

    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', cleanup);
  });

  // ----- горячие клавиши панели -----

  window.addEventListener('keydown', (e) => {
    const key = e.key;

    if (key === 'Escape' && settingsOpen) {
      e.preventDefault();
      closeSettings();
      return;
    }

    if (e.ctrlKey && !e.altKey && !e.metaKey) {
      if (e.shiftKey) {
        const shiftLower = key.toLowerCase();
        if (key === 'Tab') {
          e.preventDefault();
          send({ cmd: 'prev_tab' });
        } else if (shiftLower === 't') {
          e.preventDefault();
          send({ cmd: 'reopen_tab' });
        } else if (shiftLower === 'o') {
          e.preventDefault();
          if (settingsOpen) {
            closeSettings(false);
          }
          send({ cmd: 'open_library', tab: 'bookmarks' });
        }
        return;
      }
      const lower = key.toLowerCase();
      if (lower === 't') {
        e.preventDefault();
        send({ cmd: 'new_tab' });
      } else if (lower === 'w') {
        e.preventDefault();
        send({ cmd: 'close_tab' });
      } else if (lower === 'r') {
        e.preventDefault();
        send({ cmd: 'reload' });
      } else if (lower === 'd') {
        e.preventDefault();
        if (!bookmarkBtn.disabled) {
          send({ cmd: 'toggle_bookmark' });
        }
      } else if (lower === 'h') {
        e.preventDefault();
        if (settingsOpen) {
          closeSettings(false);
        }
        send({ cmd: 'open_library', tab: 'history' });
      } else if (lower === 'l') {
        e.preventDefault();
        focusAddress();
      } else if (key === '=' || key === '+') {
        e.preventDefault();
        send({ cmd: 'zoom', delta: 1 });
      } else if (key === '-' || key === '_') {
        e.preventDefault();
        send({ cmd: 'zoom', delta: -1 });
      } else if (key === '0') {
        e.preventDefault();
        send({ cmd: 'reset_zoom' });
      } else if (key === 'Tab') {
        e.preventDefault();
        send({ cmd: 'next_tab' });
      } else if (key >= '1' && key <= '8') {
        e.preventDefault();
        send({ cmd: 'select_tab', index: Number(key) - 1 });
      } else if (key === '9') {
        e.preventDefault();
        send({ cmd: 'select_last' });
      }
      return;
    }

    if (e.altKey && !e.ctrlKey && !e.metaKey) {
      if (key === 'ArrowLeft') {
        e.preventDefault();
        send({ cmd: 'back' });
      } else if (key === 'ArrowRight') {
        e.preventDefault();
        send({ cmd: 'forward' });
      }
      return;
    }

    if (key === 'F5') {
      e.preventDefault();
      send({ cmd: 'reload' });
    } else if (key === 'F11') {
      e.preventDefault();
      send({ cmd: 'toggle_fullscreen' });
    } else if (key === 'F12') {
      e.preventDefault();
      send({ cmd: 'devtools' });
    }
  });

  send({ cmd: 'ready' });
})();
