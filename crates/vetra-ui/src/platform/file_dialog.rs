use std::path::{Path, PathBuf};
use vetra_core::PageSaveFormat;

#[derive(Debug, Clone)]
pub(crate) struct SavePageDialogStrings {
    pub(crate) title: String,
    pub(crate) filter_mhtml: String,
    pub(crate) filter_html: String,
    pub(crate) filter_pdf: String,
}

#[derive(Debug, Clone)]
pub(crate) struct OpenFileDialogStrings {
    pub(crate) title: String,
    pub(crate) filter_all: String,
}

fn strip_known_save_extension(filename: &str) -> &str {
    for suffix in [".mhtml", ".mht", ".html", ".htm", ".pdf"] {
        if let Some(prefix_len) = filename.len().checked_sub(suffix.len())
            && prefix_len > 0
            && filename.is_char_boundary(prefix_len)
            && filename[prefix_len..].eq_ignore_ascii_case(suffix)
        {
            return &filename[..prefix_len];
        }
    }
    filename
}

fn parse_test_auto_save_format(raw: Option<&str>) -> PageSaveFormat {
    match raw.map(str::trim) {
        Some(v) if v.eq_ignore_ascii_case("html") || v.eq_ignore_ascii_case("htm") => {
            PageSaveFormat::HtmlOnly
        }
        Some(v) if v.eq_ignore_ascii_case("pdf") => PageSaveFormat::Pdf,
        _ => PageSaveFormat::Mhtml,
    }
}

fn resolve_test_auto_save_target(
    auto_dir: &Path,
    format_hint: Option<&str>,
    suggested_filename: &str,
) -> (PathBuf, PageSaveFormat) {
    let format = parse_test_auto_save_format(format_hint);
    let stem = strip_known_save_extension(suggested_filename).trim();
    let base = if stem.is_empty() { "page" } else { stem };
    let target = format.ensure_path_extension(&auto_dir.join(base));
    (target, format)
}

/// Opens the native OS "Save Page As" file dialog on a dedicated STA thread (or resolves
/// immediately into `VETRA_TEST_AUTO_SAVE_DIR` during automated headless smoke tests).
pub(crate) fn show_save_page_dialog_blocking(
    owner_hwnd_raw: usize,
    suggested_filename: &str,
    strings: SavePageDialogStrings,
) -> Option<(PathBuf, PageSaveFormat)> {
    if let Some(auto_dir_os) =
        std::env::var_os("VETRA_TEST_AUTO_SAVE_DIR").filter(|v| !v.is_empty())
    {
        let auto_dir = PathBuf::from(auto_dir_os);
        let _ = std::fs::create_dir_all(&auto_dir);
        let fmt_env = std::env::var("VETRA_TEST_AUTO_SAVE_FORMAT").ok();
        return Some(resolve_test_auto_save_target(
            &auto_dir,
            fmt_env.as_deref(),
            suggested_filename,
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let suggested = suggested_filename.to_string();
        std::thread::spawn(move || {
            show_windows_save_page_dialog(owner_hwnd_raw, &suggested, &strings)
        })
        .join()
        .ok()
        .flatten()
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (owner_hwnd_raw, suggested_filename, strings);
        None
    }
}

#[cfg(target_os = "windows")]
fn encode_wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
mod win32_com_dialogs {
    use super::{
        OpenFileDialogStrings, SavePageDialogStrings, encode_wide_null, strip_known_save_extension,
    };
    use core::ffi::c_void;
    use std::path::{Path, PathBuf};
    use vetra_core::PageSaveFormat;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
    use windows_sys::core::{GUID, HRESULT};

    #[repr(C)]
    struct ComDlgFilterSpec {
        psz_name: *const u16,
        psz_spec: *const u16,
    }

    #[repr(C)]
    struct IShellItem {
        lp_vtbl: *const IShellItemVtbl,
    }

    #[repr(C)]
    struct IShellItemVtbl {
        query_interface:
            unsafe extern "system" fn(*mut IShellItem, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut IShellItem) -> u32,
        release: unsafe extern "system" fn(*mut IShellItem) -> u32,
        bind_to_handler: unsafe extern "system" fn(
            *mut IShellItem,
            *mut c_void,
            *const GUID,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        get_parent: unsafe extern "system" fn(*mut IShellItem, *mut *mut IShellItem) -> HRESULT,
        get_display_name: unsafe extern "system" fn(*mut IShellItem, i32, *mut *mut u16) -> HRESULT,
        get_attributes: unsafe extern "system" fn(*mut IShellItem, u32, *mut u32) -> HRESULT,
        compare:
            unsafe extern "system" fn(*mut IShellItem, *mut IShellItem, u32, *mut i32) -> HRESULT,
    }

    #[repr(C)]
    struct IFileDialog {
        lp_vtbl: *const IFileDialogVtbl,
    }

    #[repr(C)]
    struct IFileDialogVtbl {
        query_interface:
            unsafe extern "system" fn(*mut IFileDialog, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut IFileDialog) -> u32,
        release: unsafe extern "system" fn(*mut IFileDialog) -> u32,
        show: unsafe extern "system" fn(*mut IFileDialog, HWND) -> HRESULT,
        set_file_types: unsafe extern "system" fn(*mut IFileDialog, u32, *const c_void) -> HRESULT,
        set_file_type_index: unsafe extern "system" fn(*mut IFileDialog, u32) -> HRESULT,
        get_file_type_index: unsafe extern "system" fn(*mut IFileDialog, *mut u32) -> HRESULT,
        advise: unsafe extern "system" fn(*mut IFileDialog, *mut c_void, *mut u32) -> HRESULT,
        unadvise: unsafe extern "system" fn(*mut IFileDialog, u32) -> HRESULT,
        set_options: unsafe extern "system" fn(*mut IFileDialog, u32) -> HRESULT,
        get_options: unsafe extern "system" fn(*mut IFileDialog, *mut u32) -> HRESULT,
        set_default_folder: unsafe extern "system" fn(*mut IFileDialog, *mut IShellItem) -> HRESULT,
        set_folder: unsafe extern "system" fn(*mut IFileDialog, *mut IShellItem) -> HRESULT,
        get_folder: unsafe extern "system" fn(*mut IFileDialog, *mut *mut IShellItem) -> HRESULT,
        get_current_selection:
            unsafe extern "system" fn(*mut IFileDialog, *mut *mut IShellItem) -> HRESULT,
        set_file_name: unsafe extern "system" fn(*mut IFileDialog, *const u16) -> HRESULT,
        get_file_name: unsafe extern "system" fn(*mut IFileDialog, *mut *mut u16) -> HRESULT,
        set_title: unsafe extern "system" fn(*mut IFileDialog, *const u16) -> HRESULT,
        set_ok_button_label: unsafe extern "system" fn(*mut IFileDialog, *const u16) -> HRESULT,
        set_file_name_label: unsafe extern "system" fn(*mut IFileDialog, *const u16) -> HRESULT,
        get_result: unsafe extern "system" fn(*mut IFileDialog, *mut *mut IShellItem) -> HRESULT,
    }

    #[repr(C)]
    struct IFileSaveDialog {
        lp_vtbl: *const IFileSaveDialogVtbl,
    }

    #[repr(C)]
    struct IFileSaveDialogVtbl {
        query_interface: unsafe extern "system" fn(
            *mut IFileSaveDialog,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut IFileSaveDialog) -> u32,
        release: unsafe extern "system" fn(*mut IFileSaveDialog) -> u32,
        show: unsafe extern "system" fn(*mut IFileSaveDialog, HWND) -> HRESULT,
        set_file_types: unsafe extern "system" fn(
            *mut IFileSaveDialog,
            u32,
            *const ComDlgFilterSpec,
        ) -> HRESULT,
        set_file_type_index: unsafe extern "system" fn(*mut IFileSaveDialog, u32) -> HRESULT,
        get_file_type_index: unsafe extern "system" fn(*mut IFileSaveDialog, *mut u32) -> HRESULT,
        advise: unsafe extern "system" fn(*mut IFileSaveDialog, *mut c_void, *mut u32) -> HRESULT,
        unadvise: unsafe extern "system" fn(*mut IFileSaveDialog, u32) -> HRESULT,
        set_options: unsafe extern "system" fn(*mut IFileSaveDialog, u32) -> HRESULT,
        get_options: unsafe extern "system" fn(*mut IFileSaveDialog, *mut u32) -> HRESULT,
        set_default_folder:
            unsafe extern "system" fn(*mut IFileSaveDialog, *mut IShellItem) -> HRESULT,
        set_folder: unsafe extern "system" fn(*mut IFileSaveDialog, *mut IShellItem) -> HRESULT,
        get_folder:
            unsafe extern "system" fn(*mut IFileSaveDialog, *mut *mut IShellItem) -> HRESULT,
        get_current_selection:
            unsafe extern "system" fn(*mut IFileSaveDialog, *mut *mut IShellItem) -> HRESULT,
        set_file_name: unsafe extern "system" fn(*mut IFileSaveDialog, *const u16) -> HRESULT,
        get_file_name: unsafe extern "system" fn(*mut IFileSaveDialog, *mut *mut u16) -> HRESULT,
        set_title: unsafe extern "system" fn(*mut IFileSaveDialog, *const u16) -> HRESULT,
        set_ok_button_label: unsafe extern "system" fn(*mut IFileSaveDialog, *const u16) -> HRESULT,
        set_file_name_label: unsafe extern "system" fn(*mut IFileSaveDialog, *const u16) -> HRESULT,
        get_result:
            unsafe extern "system" fn(*mut IFileSaveDialog, *mut *mut IShellItem) -> HRESULT,
        add_place: unsafe extern "system" fn(*mut IFileSaveDialog, *mut IShellItem, i32) -> HRESULT,
        set_default_extension:
            unsafe extern "system" fn(*mut IFileSaveDialog, *const u16) -> HRESULT,
        close: unsafe extern "system" fn(*mut IFileSaveDialog, HRESULT) -> HRESULT,
        set_client_guid: unsafe extern "system" fn(*mut IFileSaveDialog, *const GUID) -> HRESULT,
        clear_client_data: unsafe extern "system" fn(*mut IFileSaveDialog) -> HRESULT,
        set_filter: unsafe extern "system" fn(*mut IFileSaveDialog, *mut c_void) -> HRESULT,
    }

    #[repr(C)]
    struct IShellItemArray {
        lp_vtbl: *const IShellItemArrayVtbl,
    }

    #[repr(C)]
    struct IShellItemArrayVtbl {
        query_interface: unsafe extern "system" fn(
            *mut IShellItemArray,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut IShellItemArray) -> u32,
        release: unsafe extern "system" fn(*mut IShellItemArray) -> u32,
        bind_to_handler: unsafe extern "system" fn(
            *mut IShellItemArray,
            *mut c_void,
            *const GUID,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        get_property_store: unsafe extern "system" fn(
            *mut IShellItemArray,
            i32,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        get_property_description_list: unsafe extern "system" fn(
            *mut IShellItemArray,
            *const c_void,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        get_attributes:
            unsafe extern "system" fn(*mut IShellItemArray, i32, u32, *mut u32) -> HRESULT,
        get_count: unsafe extern "system" fn(*mut IShellItemArray, *mut u32) -> HRESULT,
        get_item_at:
            unsafe extern "system" fn(*mut IShellItemArray, u32, *mut *mut IShellItem) -> HRESULT,
    }

    #[repr(C)]
    struct IFileOpenDialog {
        lp_vtbl: *const IFileOpenDialogVtbl,
    }

    #[repr(C)]
    struct IFileOpenDialogVtbl {
        query_interface: unsafe extern "system" fn(
            *mut IFileOpenDialog,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut IFileOpenDialog) -> u32,
        release: unsafe extern "system" fn(*mut IFileOpenDialog) -> u32,
        show: unsafe extern "system" fn(*mut IFileOpenDialog, HWND) -> HRESULT,
        set_file_types: unsafe extern "system" fn(
            *mut IFileOpenDialog,
            u32,
            *const ComDlgFilterSpec,
        ) -> HRESULT,
        set_file_type_index: unsafe extern "system" fn(*mut IFileOpenDialog, u32) -> HRESULT,
        get_file_type_index: unsafe extern "system" fn(*mut IFileOpenDialog, *mut u32) -> HRESULT,
        advise: unsafe extern "system" fn(*mut IFileOpenDialog, *mut c_void, *mut u32) -> HRESULT,
        unadvise: unsafe extern "system" fn(*mut IFileOpenDialog, u32) -> HRESULT,
        set_options: unsafe extern "system" fn(*mut IFileOpenDialog, u32) -> HRESULT,
        get_options: unsafe extern "system" fn(*mut IFileOpenDialog, *mut u32) -> HRESULT,
        set_default_folder:
            unsafe extern "system" fn(*mut IFileOpenDialog, *mut IShellItem) -> HRESULT,
        set_folder: unsafe extern "system" fn(*mut IFileOpenDialog, *mut IShellItem) -> HRESULT,
        get_folder:
            unsafe extern "system" fn(*mut IFileOpenDialog, *mut *mut IShellItem) -> HRESULT,
        get_current_selection:
            unsafe extern "system" fn(*mut IFileOpenDialog, *mut *mut IShellItem) -> HRESULT,
        set_file_name: unsafe extern "system" fn(*mut IFileOpenDialog, *const u16) -> HRESULT,
        get_file_name: unsafe extern "system" fn(*mut IFileOpenDialog, *mut *mut u16) -> HRESULT,
        set_title: unsafe extern "system" fn(*mut IFileOpenDialog, *const u16) -> HRESULT,
        set_ok_button_label: unsafe extern "system" fn(*mut IFileOpenDialog, *const u16) -> HRESULT,
        set_file_name_label: unsafe extern "system" fn(*mut IFileOpenDialog, *const u16) -> HRESULT,
        get_result:
            unsafe extern "system" fn(*mut IFileOpenDialog, *mut *mut IShellItem) -> HRESULT,
        add_place: unsafe extern "system" fn(*mut IFileOpenDialog, *mut IShellItem, i32) -> HRESULT,
        set_default_extension:
            unsafe extern "system" fn(*mut IFileOpenDialog, *const u16) -> HRESULT,
        close: unsafe extern "system" fn(*mut IFileOpenDialog, HRESULT) -> HRESULT,
        set_client_guid: unsafe extern "system" fn(*mut IFileOpenDialog, *const GUID) -> HRESULT,
        clear_client_data: unsafe extern "system" fn(*mut IFileOpenDialog) -> HRESULT,
        set_filter: unsafe extern "system" fn(*mut IFileOpenDialog, *mut c_void) -> HRESULT,
        get_results:
            unsafe extern "system" fn(*mut IFileOpenDialog, *mut *mut IShellItemArray) -> HRESULT,
        get_selected_items:
            unsafe extern "system" fn(*mut IFileOpenDialog, *mut *mut IShellItemArray) -> HRESULT,
    }

    // CLSID_FileSaveDialog: {C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}
    const CLSID_FILE_SAVE_DIALOG: GUID = GUID {
        data1: 0xC0B4_E2F3,
        data2: 0xBA21,
        data3: 0x4773,
        data4: [0x8D, 0xBA, 0x33, 0x5E, 0xC9, 0x46, 0xEB, 0x8B],
    };
    // IID_IFileSaveDialog: {84BCCD23-5FDE-4CDB-AEA4-AF64B83D78AB}
    const IID_IFILE_SAVE_DIALOG: GUID = GUID {
        data1: 0x84BC_CD23,
        data2: 0x5FDE,
        data3: 0x4CDB,
        data4: [0xAE, 0xA4, 0xAF, 0x64, 0xB8, 0x3D, 0x78, 0xAB],
    };
    // CLSID_FileOpenDialog: {DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}
    const CLSID_FILE_OPEN_DIALOG: GUID = GUID {
        data1: 0xDC1C_5A9C,
        data2: 0xE88A,
        data3: 0x4DDE,
        data4: [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
    };
    // IID_IFileDialog: {42F85136-DB7E-439C-85F1-E4075D135FC8}
    const IID_IFILE_DIALOG: GUID = GUID {
        data1: 0x42F8_5136,
        data2: 0xDB7E,
        data3: 0x439C,
        data4: [0x85, 0xF1, 0xE4, 0x07, 0x5D, 0x13, 0x5F, 0xC8],
    };
    // IID_IFileOpenDialog: {D57C7288-D4AD-4768-BE02-9D969532D960}
    const IID_IFILE_OPEN_DIALOG: GUID = GUID {
        data1: 0xD57C_7288,
        data2: 0xD4AD,
        data3: 0x4768,
        data4: [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60],
    };

    const ERROR_CANCELLED_HRESULT: HRESULT = 0x8007_04C7_u32.cast_signed();
    const FOS_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const FOS_NOCHANGEDIR: u32 = 0x0000_0008;
    const FOS_PICKFOLDERS: u32 = 0x0000_0020;
    const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
    const FOS_ALLOWMULTISELECT: u32 = 0x0000_0200;
    const FOS_PATHMUSTEXIST: u32 = 0x0000_0800;
    const FOS_FILEMUSTEXIST: u32 = 0x0000_1000;
    const SIGDN_FILESYSPATH: i32 = 0x8005_8000_u32.cast_signed();

    struct ComApartmentGuard;
    impl ComApartmentGuard {
        unsafe fn init_sta() -> Result<Self, HRESULT> {
            let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
            if hr < 0 { Err(hr) } else { Ok(Self) }
        }
    }
    impl Drop for ComApartmentGuard {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    struct SaveDialogGuard(*mut IFileSaveDialog);
    impl Drop for SaveDialogGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = (*self.0).lp_vtbl;
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(self.0);
                    }
                }
            }
        }
    }

    struct FileDialogGuard(*mut IFileDialog);
    impl Drop for FileDialogGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = (*self.0).lp_vtbl;
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(self.0);
                    }
                }
            }
        }
    }

    struct OpenDialogGuard(*mut IFileOpenDialog);
    impl Drop for OpenDialogGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = (*self.0).lp_vtbl;
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(self.0);
                    }
                }
            }
        }
    }

    struct ShellItemArrayGuard(*mut IShellItemArray);
    impl Drop for ShellItemArrayGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = (*self.0).lp_vtbl;
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(self.0);
                    }
                }
            }
        }
    }

    struct ShellItemGuard(*mut IShellItem);
    impl ShellItemGuard {
        unsafe fn display_path(&self) -> Option<String> {
            if self.0.is_null() {
                return None;
            }
            unsafe {
                let item_vtbl = (*self.0).lp_vtbl;
                if item_vtbl.is_null() {
                    return None;
                }
                let mut raw_path_w: *mut u16 = std::ptr::null_mut();
                if ((*item_vtbl).get_display_name)(self.0, SIGDN_FILESYSPATH, &raw mut raw_path_w)
                    < 0
                    || raw_path_w.is_null()
                {
                    return None;
                }
                let path_str = read_co_task_mem_wide_string(raw_path_w);
                (!path_str.trim().is_empty()).then_some(path_str)
            }
        }
    }
    impl Drop for ShellItemGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = (*self.0).lp_vtbl;
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(self.0);
                    }
                }
            }
        }
    }

    unsafe fn read_co_task_mem_wide_string(raw_w: *mut u16) -> String {
        unsafe {
            let mut len = 0usize;
            while *raw_w.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw_w, len));
            CoTaskMemFree(raw_w.cast());
            text
        }
    }

    unsafe fn resolve_owner_hwnd(owner_hwnd_raw: usize) -> HWND {
        if owner_hwnd_raw != 0 && unsafe { IsWindow(owner_hwnd_raw as HWND) } != 0 {
            owner_hwnd_raw as HWND
        } else {
            std::ptr::null_mut()
        }
    }

    unsafe fn configure_save_dialog(
        dlg: *mut IFileSaveDialog,
        vtbl: &IFileSaveDialogVtbl,
        suggested_filename: &str,
        strings: &SavePageDialogStrings,
    ) -> bool {
        unsafe {
            let mut opts: u32 = 0;
            let _ = (vtbl.get_options)(dlg, &raw mut opts);
            let _ = (vtbl.set_options)(
                dlg,
                opts | FOS_OVERWRITEPROMPT
                    | FOS_PATHMUSTEXIST
                    | FOS_FORCEFILESYSTEM
                    | FOS_NOCHANGEDIR,
            );

            let title_w = encode_wide_null(&strings.title);
            let _ = (vtbl.set_title)(dlg, title_w.as_ptr());

            let mhtml_name_w = encode_wide_null(&strings.filter_mhtml);
            let mhtml_spec_w = encode_wide_null("*.mhtml;*.mht");
            let html_name_w = encode_wide_null(&strings.filter_html);
            let html_spec_w = encode_wide_null("*.html;*.htm");
            let pdf_name_w = encode_wide_null(&strings.filter_pdf);
            let pdf_spec_w = encode_wide_null("*.pdf");
            let filters = [
                ComDlgFilterSpec {
                    psz_name: mhtml_name_w.as_ptr(),
                    psz_spec: mhtml_spec_w.as_ptr(),
                },
                ComDlgFilterSpec {
                    psz_name: html_name_w.as_ptr(),
                    psz_spec: html_spec_w.as_ptr(),
                },
                ComDlgFilterSpec {
                    psz_name: pdf_name_w.as_ptr(),
                    psz_spec: pdf_spec_w.as_ptr(),
                },
            ];
            if (vtbl.set_file_types)(
                dlg,
                vetra_core::num::usize_to_u32(filters.len()),
                filters.as_ptr(),
            ) < 0
            {
                return false;
            }
            let _ = (vtbl.set_file_type_index)(dlg, 1);

            let default_ext_w = encode_wide_null("mhtml");
            let _ = (vtbl.set_default_extension)(dlg, default_ext_w.as_ptr());

            let stem = strip_known_save_extension(suggested_filename);
            let file_name_w = encode_wide_null(if stem.trim().is_empty() { "page" } else { stem });
            let _ = (vtbl.set_file_name)(dlg, file_name_w.as_ptr());
            true
        }
    }

    #[cfg(test)]
    unsafe fn read_save_dialog_test_probe(
        dlg: *mut IFileSaveDialog,
        vtbl: &IFileSaveDialogVtbl,
    ) -> Option<(PathBuf, PageSaveFormat)> {
        unsafe {
            let mut idx: u32 = 0;
            if (vtbl.get_file_type_index)(dlg, &raw mut idx) < 0 || idx != 1 {
                return None;
            }
            let mut raw_name_w: *mut u16 = std::ptr::null_mut();
            if (vtbl.get_file_name)(dlg, &raw mut raw_name_w) < 0 || raw_name_w.is_null() {
                return None;
            }
            let name_str = read_co_task_mem_wide_string(raw_name_w);
            Some((
                PageSaveFormat::Mhtml.ensure_path_extension(Path::new(&name_str)),
                PageSaveFormat::Mhtml,
            ))
        }
    }

    pub(super) fn show_save_page_dialog(
        owner_hwnd_raw: usize,
        suggested_filename: &str,
        strings: &SavePageDialogStrings,
    ) -> Option<(PathBuf, PageSaveFormat)> {
        unsafe {
            let _com_guard = match ComApartmentGuard::init_sta() {
                Ok(guard) => guard,
                Err(hr_init) => {
                    tracing::warn!(
                        hr = format_args!("0x{:08X}", hr_init.cast_unsigned()),
                        "CoInitializeEx(STA) failed for Save Page dialog"
                    );
                    return None;
                }
            };

            let mut dlg_ptr: *mut c_void = std::ptr::null_mut();
            let hr_create = CoCreateInstance(
                &CLSID_FILE_SAVE_DIALOG,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IFILE_SAVE_DIALOG,
                &raw mut dlg_ptr,
            );
            if hr_create < 0 || dlg_ptr.is_null() {
                tracing::warn!(
                    hr = format_args!("0x{:08X}", hr_create.cast_unsigned()),
                    "CoCreateInstance(CLSID_FileSaveDialog) failed"
                );
                return None;
            }
            let dlg = dlg_ptr.cast::<IFileSaveDialog>();
            let _dlg_guard = SaveDialogGuard(dlg);
            let vtbl = (*dlg).lp_vtbl.as_ref()?;
            if !configure_save_dialog(dlg, vtbl, suggested_filename, strings) {
                return None;
            }

            #[cfg(test)]
            if owner_hwnd_raw == usize::MAX {
                return read_save_dialog_test_probe(dlg, vtbl);
            }

            let hr_show = (vtbl.show)(dlg, resolve_owner_hwnd(owner_hwnd_raw));
            if hr_show < 0 {
                if hr_show != ERROR_CANCELLED_HRESULT {
                    tracing::warn!(
                        hr = format_args!("0x{:08X}", hr_show.cast_unsigned()),
                        "IFileSaveDialog::Show failed"
                    );
                }
                return None;
            }

            let mut filter_index: u32 = 1;
            let _ = (vtbl.get_file_type_index)(dlg, &raw mut filter_index);
            let format = PageSaveFormat::from_filter_index(filter_index);

            let mut item_ptr: *mut IShellItem = std::ptr::null_mut();
            if (vtbl.get_result)(dlg, &raw mut item_ptr) < 0 || item_ptr.is_null() {
                return None;
            }
            let item_guard = ShellItemGuard(item_ptr);
            let path_str = item_guard.display_path()?;
            Some((format.ensure_path_extension(Path::new(&path_str)), format))
        }
    }

    pub(super) fn show_pick_folder_dialog(owner_hwnd_raw: usize, title: &str) -> Option<PathBuf> {
        unsafe {
            let _com_guard = ComApartmentGuard::init_sta().ok()?;

            let mut dlg_ptr: *mut c_void = std::ptr::null_mut();
            if CoCreateInstance(
                &CLSID_FILE_OPEN_DIALOG,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IFILE_DIALOG,
                &raw mut dlg_ptr,
            ) < 0
                || dlg_ptr.is_null()
            {
                return None;
            }
            let dlg = dlg_ptr.cast::<IFileDialog>();
            let _dlg_guard = FileDialogGuard(dlg);
            let vtbl = (*dlg).lp_vtbl.as_ref()?;

            let mut opts: u32 = 0;
            let _ = (vtbl.get_options)(dlg, &raw mut opts);
            let _ = (vtbl.set_options)(
                dlg,
                opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR,
            );
            let title_w = encode_wide_null(title);
            let _ = (vtbl.set_title)(dlg, title_w.as_ptr());

            if (vtbl.show)(dlg, resolve_owner_hwnd(owner_hwnd_raw)) < 0 {
                return None;
            }

            let mut item_ptr: *mut IShellItem = std::ptr::null_mut();
            if (vtbl.get_result)(dlg, &raw mut item_ptr) < 0 || item_ptr.is_null() {
                return None;
            }
            let item_guard = ShellItemGuard(item_ptr);
            item_guard.display_path().map(PathBuf::from)
        }
    }

    unsafe fn configure_open_dialog(
        dlg: *mut IFileOpenDialog,
        vtbl: &IFileOpenDialogVtbl,
        strings: &OpenFileDialogStrings,
    ) -> bool {
        unsafe {
            let mut opts: u32 = 0;
            let _ = (vtbl.get_options)(dlg, &raw mut opts);
            let _ = (vtbl.set_options)(
                dlg,
                opts | FOS_ALLOWMULTISELECT
                    | FOS_FILEMUSTEXIST
                    | FOS_PATHMUSTEXIST
                    | FOS_FORCEFILESYSTEM
                    | FOS_NOCHANGEDIR,
            );

            let title_w = encode_wide_null(&strings.title);
            let _ = (vtbl.set_title)(dlg, title_w.as_ptr());

            let all_name_w = encode_wide_null(&strings.filter_all);
            let all_spec_w = encode_wide_null("*.*");
            let filters = [ComDlgFilterSpec {
                psz_name: all_name_w.as_ptr(),
                psz_spec: all_spec_w.as_ptr(),
            }];
            if (vtbl.set_file_types)(dlg, 1, filters.as_ptr()) < 0 {
                return false;
            }
            let _ = (vtbl.set_file_type_index)(dlg, 1);
            true
        }
    }

    unsafe fn collect_open_dialog_results(
        dlg: *mut IFileOpenDialog,
        vtbl: &IFileOpenDialogVtbl,
    ) -> Vec<PathBuf> {
        unsafe {
            let mut array_ptr: *mut IShellItemArray = std::ptr::null_mut();
            if (vtbl.get_results)(dlg, &raw mut array_ptr) < 0 || array_ptr.is_null() {
                return Vec::new();
            }
            let _array_guard = ShellItemArrayGuard(array_ptr);
            let Some(array_vtbl) = (*array_ptr).lp_vtbl.as_ref() else {
                return Vec::new();
            };

            let mut count: u32 = 0;
            if (array_vtbl.get_count)(array_ptr, &raw mut count) < 0 || count == 0 {
                return Vec::new();
            }
            let mut results = Vec::with_capacity(count as usize);
            for idx in 0..count {
                let mut item_ptr: *mut IShellItem = std::ptr::null_mut();
                if (array_vtbl.get_item_at)(array_ptr, idx, &raw mut item_ptr) >= 0
                    && !item_ptr.is_null()
                {
                    let item_guard = ShellItemGuard(item_ptr);
                    if let Some(path_str) = item_guard.display_path() {
                        results.push(PathBuf::from(path_str));
                    }
                }
            }
            results
        }
    }

    pub(super) fn show_open_files_dialog(
        owner_hwnd_raw: usize,
        strings: &OpenFileDialogStrings,
    ) -> Vec<PathBuf> {
        unsafe {
            let _com_guard = match ComApartmentGuard::init_sta() {
                Ok(guard) => guard,
                Err(hr_init) => {
                    tracing::warn!(
                        hr = format_args!("0x{:08X}", hr_init.cast_unsigned()),
                        "CoInitializeEx(STA) failed for Open File dialog"
                    );
                    return Vec::new();
                }
            };

            let mut dlg_ptr: *mut c_void = std::ptr::null_mut();
            let hr_create = CoCreateInstance(
                &CLSID_FILE_OPEN_DIALOG,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IFILE_OPEN_DIALOG,
                &raw mut dlg_ptr,
            );
            if hr_create < 0 || dlg_ptr.is_null() {
                tracing::warn!(
                    hr = format_args!("0x{:08X}", hr_create.cast_unsigned()),
                    "CoCreateInstance(CLSID_FileOpenDialog) failed"
                );
                return Vec::new();
            }
            let dlg = dlg_ptr.cast::<IFileOpenDialog>();
            let _dlg_guard = OpenDialogGuard(dlg);
            let Some(vtbl) = (*dlg).lp_vtbl.as_ref() else {
                return Vec::new();
            };
            if !configure_open_dialog(dlg, vtbl, strings) {
                return Vec::new();
            }

            #[cfg(test)]
            if owner_hwnd_raw == usize::MAX {
                let mut check_opts: u32 = 0;
                let mut check_idx: u32 = 0;
                if (vtbl.get_options)(dlg, &raw mut check_opts) >= 0
                    && (check_opts & FOS_ALLOWMULTISELECT) != 0
                    && (vtbl.get_file_type_index)(dlg, &raw mut check_idx) >= 0
                    && check_idx == 1
                {
                    return vec![PathBuf::from("open_dialog_probe.ok")];
                }
                return Vec::new();
            }

            let hr_show = (vtbl.show)(dlg, resolve_owner_hwnd(owner_hwnd_raw));
            if hr_show < 0 {
                if hr_show != ERROR_CANCELLED_HRESULT {
                    tracing::warn!(
                        hr = format_args!("0x{:08X}", hr_show.cast_unsigned()),
                        "IFileOpenDialog::Show failed"
                    );
                }
                return Vec::new();
            }

            collect_open_dialog_results(dlg, vtbl)
        }
    }
}

#[cfg(target_os = "windows")]
fn show_windows_save_page_dialog(
    owner_hwnd_raw: usize,
    suggested_filename: &str,
    strings: &SavePageDialogStrings,
) -> Option<(PathBuf, PageSaveFormat)> {
    win32_com_dialogs::show_save_page_dialog(owner_hwnd_raw, suggested_filename, strings)
}

/// Opens the native OS folder picker dialog on a dedicated STA thread (or returns
/// `VETRA_TEST_PICK_FOLDER_DIR` during automated tests).
pub(crate) fn show_pick_folder_dialog_blocking(
    owner_hwnd_raw: usize,
    title: &str,
) -> Option<PathBuf> {
    if let Some(test_dir) = std::env::var_os("VETRA_TEST_PICK_FOLDER_DIR").filter(|v| !v.is_empty())
    {
        return Some(PathBuf::from(test_dir));
    }

    #[cfg(target_os = "windows")]
    {
        let title_owned = title.to_string();
        std::thread::spawn(move || show_windows_pick_folder_dialog(owner_hwnd_raw, &title_owned))
            .join()
            .ok()
            .flatten()
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (owner_hwnd_raw, title);
        None
    }
}

#[cfg(target_os = "windows")]
fn show_windows_pick_folder_dialog(owner_hwnd_raw: usize, title: &str) -> Option<PathBuf> {
    win32_com_dialogs::show_pick_folder_dialog(owner_hwnd_raw, title)
}

/// Opens the native OS "Open File" dialog (with multi-select and `*.*` filter) on a dedicated
/// STA thread, or resolves `VETRA_TEST_OPEN_FILES` paths during automated tests.
pub(crate) fn show_open_files_dialog_blocking(
    owner_hwnd_raw: usize,
    strings: OpenFileDialogStrings,
) -> Vec<PathBuf> {
    if let Some(raw_paths) = std::env::var_os("VETRA_TEST_OPEN_FILES").filter(|v| !v.is_empty()) {
        return std::env::split_paths(&raw_paths)
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
    }

    #[cfg(target_os = "windows")]
    {
        std::thread::spawn(move || show_windows_open_files_dialog(owner_hwnd_raw, &strings))
            .join()
            .unwrap_or_default()
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (owner_hwnd_raw, strings);
        Vec::new()
    }
}

#[cfg(target_os = "windows")]
fn show_windows_open_files_dialog(
    owner_hwnd_raw: usize,
    strings: &OpenFileDialogStrings,
) -> Vec<PathBuf> {
    win32_com_dialogs::show_open_files_dialog(owner_hwnd_raw, strings)
}

/// Opens a file or folder with the operating system's default application.
pub(crate) fn open_path_in_os(path: &Path) {
    if !path.exists() {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: *mut core::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        const SW_SHOWNORMAL: i32 = 1;
        let op = encode_wide_null("open");
        let target = encode_wide_null(&path.to_string_lossy());
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// Opens the system file manager highlighting `path` (or opens its parent folder if unavailable).
pub(crate) fn show_file_in_os_folder(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        if path.exists() {
            let arg = format!("/select,\"{}\"", path.to_string_lossy());
            // Use raw_arg so Windows preserves the /select,"<path>" syntax cleanly.
            let _ = std::process::Command::new("explorer.exe")
                .raw_arg(arg)
                .spawn();
        } else if let Some(parent) = path.parent()
            && parent.is_dir()
        {
            open_path_in_os(parent);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if path.exists() {
            let _ = std::process::Command::new("open")
                .arg("-R")
                .arg(path)
                .spawn();
        } else if let Some(parent) = path.parent()
            && parent.is_dir()
        {
            open_path_in_os(parent);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(parent) = path.parent()
            && parent.is_dir()
        {
            open_path_in_os(parent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_auto_save_targets_across_mhtml_html_and_pdf_formats() {
        let dir = Path::new("auto_out");
        let (mhtml_path, mhtml_fmt) =
            resolve_test_auto_save_target(dir, None, "Context Demo.mhtml");
        assert_eq!(mhtml_fmt, PageSaveFormat::Mhtml);
        assert_eq!(mhtml_path, dir.join("Context Demo.mhtml"));

        let (html_path, html_fmt) =
            resolve_test_auto_save_target(dir, Some("html"), "Context Demo.mhtml");
        assert_eq!(html_fmt, PageSaveFormat::HtmlOnly);
        assert_eq!(html_path, dir.join("Context Demo.html"));

        let (pdf_path, pdf_fmt) =
            resolve_test_auto_save_target(dir, Some("PDF"), "Context Demo.mhtml");
        assert_eq!(pdf_fmt, PageSaveFormat::Pdf);
        assert_eq!(pdf_path, dir.join("Context Demo.pdf"));

        // Non-ASCII names where `len - suffix.len()` lands inside a UTF-8 sequence must not panic.
        assert_eq!(strip_known_save_extension("Отчёт!"), "Отчёт!");
        assert_eq!(strip_known_save_extension("Страница…"), "Страница…");
        assert_eq!(strip_known_save_extension("Отчёт!.mhtml"), "Отчёт!");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_save_page_dialog_com_instance_configures_filters_and_filename_on_sta_thread() {
        let strings = SavePageDialogStrings {
            title: "Save page".to_string(),
            filter_mhtml: "Webpage, single file (*.mhtml)".to_string(),
            filter_html: "Webpage, HTML only (*.html)".to_string(),
            filter_pdf: "PDF document (*.pdf)".to_string(),
        };
        let probed = std::thread::spawn(move || {
            show_windows_save_page_dialog(usize::MAX, "Context Demo.mhtml", &strings)
        })
        .join()
        .expect("join STA probe thread");
        assert_eq!(
            probed,
            Some((PathBuf::from("Context Demo.mhtml"), PageSaveFormat::Mhtml)),
            "CLSID_FileSaveDialog COM instance must initialize and accept filters/filename"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_open_files_dialog_com_instance_configures_multiselect_and_filter_on_sta_thread() {
        let strings = OpenFileDialogStrings {
            title: "Open file".to_string(),
            filter_all: "All files (*.*)".to_string(),
        };
        let probed =
            std::thread::spawn(move || show_windows_open_files_dialog(usize::MAX, &strings))
                .join()
                .expect("join STA probe thread");
        assert_eq!(
            probed,
            vec![PathBuf::from("open_dialog_probe.ok")],
            "CLSID_FileOpenDialog COM instance must initialize with FOS_ALLOWMULTISELECT and *.* filter"
        );
    }
}
