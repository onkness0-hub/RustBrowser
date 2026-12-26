// SPDX-License-Identifier: MIT

(() => {
  'use strict';

  const send = (msg) => {
    try {
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify(msg));
      }
    } catch (_) {
      // Страница без IPC (например, about:blank) — просто игнорируем.
    }
  };

  // F5, Ctrl+R, Ctrl+F и F12 обрабатывает сам WebView2 как браузерные ускорители,
  // поэтому здесь только то, чего у WebView2 нет: вкладки, адресная строка,
  // полноэкранный режим (F11) и масштаб страницы.
  window.addEventListener('keydown', (e) => {
    const key = e.key;

    if (key === 'F11') {
      e.preventDefault();
      send({ cmd: 'toggle_fullscreen' });
      return;
    }

    if (e.ctrlKey && !e.altKey && !e.metaKey) {
      if (e.shiftKey) {
        const lower = key.toLowerCase();
        if (key === 'Tab') {
          e.preventDefault();
          send({ cmd: 'prev_tab' });
        } else if (lower === 't') {
          e.preventDefault();
          send({ cmd: 'reopen_tab' });
        } else if (lower === 'o') {
          e.preventDefault();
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
      } else if (lower === 'd') {
        e.preventDefault();
        send({ cmd: 'toggle_bookmark' });
      } else if (lower === 'h') {
        e.preventDefault();
        send({ cmd: 'open_library', tab: 'history' });
      } else if (lower === 'l') {
        e.preventDefault();
        send({ cmd: 'focus_address' });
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
    }
  }, true);
})();
