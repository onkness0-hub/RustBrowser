// SPDX-License-Identifier: MIT

//! Контекстное меню вкладки.
//!
//! Панель браузера — это отдельный WebView высотой всего 84 логических
//! пикселя, поэтому HTML-меню обрезалось бы границей панели. На Windows
//! используется штатное всплывающее меню (`TrackPopupMenu`), как в проводнике
//! и других браузерах.

/// Действие, выбранное в контекстном меню вкладки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabMenuAction {
    Reload,
    Duplicate,
    Close,
    CloseOthers,
}

/// Пункты меню: `(id, подпись, доступен)`. `id = 0` — разделитель.
pub fn items(tabs_total: usize) -> [(u32, &'static str, bool); 5] {
    [
        (1, "Обновить", true),
        (2, "Дублировать", true),
        (3, "Закрыть вкладку", true),
        (4, "Закрыть другие вкладки", tabs_total > 1),
        (0, "", true),
    ]
}

/// Пункт меню по его id (0 и неизвестные значения игнорируются).
pub fn action_for(id: u32, tabs_total: usize) -> Option<TabMenuAction> {
    match id {
        1 => Some(TabMenuAction::Reload),
        2 => Some(TabMenuAction::Duplicate),
        3 => Some(TabMenuAction::Close),
        4 if tabs_total > 1 => Some(TabMenuAction::CloseOthers),
        _ => None,
    }
}

/// Показывает меню вкладки в позиции курсора. `owner` — HWND окна браузера.
/// Возвращает `None`, если пользователь закрыл меню без выбора.
#[cfg(windows)]
pub fn show_tab_menu(owner: isize, tabs_total: usize) -> Option<TabMenuAction> {
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreatePopupMenu() -> *mut c_void;
        fn AppendMenuW(menu: *mut c_void, flags: u32, id: usize, text: *const u16) -> i32;
        fn TrackPopupMenu(
            menu: *mut c_void,
            flags: u32,
            x: i32,
            y: i32,
            reserved: i32,
            owner: *mut c_void,
            rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(menu: *mut c_void) -> i32;
        fn SetForegroundWindow(window: *mut c_void) -> i32;
        fn GetCursorPos(point: *mut Point) -> i32;
        fn PostMessageW(window: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    const MF_STRING: u32 = 0x0000;
    const MF_GRAYED: u32 = 0x0001;
    const MF_SEPARATOR: u32 = 0x0800;
    const TPM_RETURNCMD: u32 = 0x0100;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const TPM_NONOTIFY: u32 = 0x0080;
    const WM_NULL: u32 = 0x0000;

    let hwnd = owner as *mut c_void;
    let mut point = Point { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (id, label, enabled) in items(tabs_total) {
            if id == 0 {
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                continue;
            }
            let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
            let flags = MF_STRING | if enabled { 0 } else { MF_GRAYED };
            AppendMenuW(menu, flags, id as usize, wide.as_ptr());
        }
        // Меню должно корректно закрыться при клике мимо окна.
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        action_for(chosen as u32, tabs_total)
    }
}

#[cfg(not(windows))]
pub fn show_tab_menu(_owner: isize, _tabs_total: usize) -> Option<TabMenuAction> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_maps_ids_to_actions() {
        assert_eq!(action_for(1, 1), Some(TabMenuAction::Reload));
        assert_eq!(action_for(2, 1), Some(TabMenuAction::Duplicate));
        assert_eq!(action_for(3, 1), Some(TabMenuAction::Close));
        assert_eq!(action_for(4, 3), Some(TabMenuAction::CloseOthers));
        // «Закрыть другие» недоступно для единственной вкладки.
        assert_eq!(action_for(4, 1), None);
        assert_eq!(action_for(0, 3), None);
        assert_eq!(action_for(99, 3), None);
    }

    #[test]
    fn items_are_stable_and_disable_close_others_for_one_tab() {
        let single = items(1);
        assert_eq!(single.len(), 5);
        assert!(
            single
                .iter()
                .any(|(id, label, ok)| *id == 4 && *label == "Закрыть другие вкладки" && !*ok)
        );
        assert!(
            single
                .iter()
                .any(|(id, label, ok)| *id == 0 && label.is_empty() && *ok)
        );
        let many = items(2);
        assert!(many.iter().any(|(id, _, ok)| *id == 4 && *ok));
    }
}
