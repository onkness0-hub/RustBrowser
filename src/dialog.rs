// SPDX-License-Identifier: MIT

//! Системные диалоги выбора файла и папки.
//!
//! На Windows используются штатные `GetOpenFileNameW` и `SHBrowseForFolderW`,
//! чтобы не тянуть в релизную сборку лишние зависимости.

use std::path::PathBuf;

/// Диалог выбора ZIP-архива с плагином. `owner` — HWND родительского окна.
pub fn pick_plugin_zip(owner: Option<isize>) -> Option<PathBuf> {
    imp::pick_zip(owner)
}

/// Диалог выбора папки с плагином.
pub fn pick_plugin_folder(owner: Option<isize>) -> Option<PathBuf> {
    imp::pick_folder(owner)
}

#[cfg(windows)]
mod imp {
    use super::PathBuf;
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;
    use std::ptr;

    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut c_void,
        h_instance: *mut c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *mut c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[repr(C)]
    struct BrowseInfoW {
        hwnd_owner: *mut c_void,
        pidl_root: *const c_void,
        psz_display_name: *const u16,
        lpsz_title: *const u16,
        ul_flags: u32,
        lpfn: *mut c_void,
        l_param: isize,
        i_image: i32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHBrowseForFolderW(browse_info: *mut BrowseInfoW) -> *mut c_void;
        fn SHGetPathFromIDListW(pidl: *const c_void, path: *mut u16) -> i32;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(pv: *mut c_void);
    }

    const OFN_EXPLORER: u32 = 0x0008_0000;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_HIDEREADONLY: u32 = 0x0000_0004;

    const BIF_RETURNONLYFSDIRS: u32 = 0x0000_0001;
    const BIF_EDITBOX: u32 = 0x0000_0010;
    const BIF_NEWDIALOGSTYLE: u32 = 0x0000_0040;

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide_until_nul(buffer: &[u16]) -> Option<PathBuf> {
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&buffer[..len])))
    }

    pub fn pick_zip(owner: Option<isize>) -> Option<PathBuf> {
        // Двойной NUL в конце обязателен для списка фильтров.
        let filter_text = "Архивы плагинов (*.zip)\0*.zip\0Все файлы (*.*)\0*.*\0";
        let filter: Vec<u16> = filter_text
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let title = to_wide("Установить плагин из ZIP");
        let extension = to_wide("zip");
        let mut file_buffer = vec![0u16; 32768];

        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: owner.unwrap_or(0) as *mut c_void,
            h_instance: ptr::null_mut(),
            lpstr_filter: filter.as_ptr(),
            lpstr_custom_filter: ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buffer.as_mut_ptr(),
            n_max_file: file_buffer.len() as u32,
            lpstr_file_title: ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: ptr::null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_EXPLORER
                | OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_HIDEREADONLY,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: extension.as_ptr(),
            l_cust_data: 0,
            lpfn_hook: ptr::null_mut(),
            lp_template_name: ptr::null(),
            pv_reserved: ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        from_wide_until_nul(&file_buffer)
    }

    pub fn pick_folder(owner: Option<isize>) -> Option<PathBuf> {
        // BIF_NEWDIALOGSTYLE требует инициализированного COM (STA).
        let init = unsafe { CoInitializeEx(ptr::null_mut(), 0x2) };
        let title = to_wide("Выберите папку с плагином (внутри должен быть plugin.json)");
        let mut browse = BrowseInfoW {
            hwnd_owner: owner.unwrap_or(0) as *mut c_void,
            pidl_root: ptr::null(),
            psz_display_name: ptr::null(),
            lpsz_title: title.as_ptr(),
            ul_flags: BIF_RETURNONLYFSDIRS | BIF_EDITBOX | BIF_NEWDIALOGSTYLE,
            lpfn: ptr::null_mut(),
            l_param: 0,
            i_image: 0,
        };
        let pidl = unsafe { SHBrowseForFolderW(&mut browse) };
        let mut result = None;
        if !pidl.is_null() {
            let mut buffer = vec![0u16; 32768];
            let ok = unsafe { SHGetPathFromIDListW(pidl, buffer.as_mut_ptr()) };
            if ok != 0 {
                result = from_wide_until_nul(&buffer);
            }
            unsafe { CoTaskMemFree(pidl) };
        }
        if init >= 0 {
            unsafe { CoUninitialize() };
        }
        result
    }
}

#[cfg(not(windows))]
mod imp {
    use super::PathBuf;

    pub fn pick_zip(_owner: Option<isize>) -> Option<PathBuf> {
        None
    }

    pub fn pick_folder(_owner: Option<isize>) -> Option<PathBuf> {
        None
    }
}
