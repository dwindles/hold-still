//! One Windows call without a safe binding elsewhere: telling Explorer that file types changed, so
//! it reads their icons, previews and programs again.

/// Tells Windows that the registered file types changed. Does nothing on other systems.
pub fn file_types_changed() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        // SAFETY: this event takes no items: both pointers must be null, as SHCNF_IDLIST allows.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    }
}
