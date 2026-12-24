//! The preview of a `.still` file in Windows Explorer: a COM thumbnail provider that shows the picture
//! Hold Still keeps in the file. The app registers it for the user who asks for it
//! (`photocraft-ui-egui`'s `still_files`). Windows runs it in a process of its own, apart from Explorer.
#![cfg(windows)]

mod picture;

use std::cell::RefCell;
use std::ffi::c_void;
use std::io::{Error, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};

pub use picture::{Picture, preview};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, E_UNEXPECTED, S_FALSE, S_OK};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl};
use windows::Win32::UI::Shell::{IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_ARGB};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

/// The provider's class; `still_files` registers the same one.
pub const CLASS: GUID = GUID::from_u128(0xe1b92d2b7eca4e84a72e2b9f2c07b735);

/// Objects in use: the library may be unloaded at none.
static IN_USE: AtomicUsize = AtomicUsize::new(0);

struct Use;

impl Use {
    fn new() -> Self {
        IN_USE.fetch_add(1, Ordering::SeqCst);
        Use
    }
}

impl Drop for Use {
    fn drop(&mut self) {
        IN_USE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The file Windows hands over, as Rust reads one.
struct File(IStream);

impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let (mut got, want) = (0u32, u32::try_from(buf.len()).unwrap_or(u32::MAX));
        // SAFETY: `buf` holds at least `want` bytes and `got` outlives the call.
        unsafe { self.0.Read(buf.as_mut_ptr().cast(), want, Some(&raw mut got)) }.ok().map_err(Error::other)?;
        Ok((got as usize).min(buf.len()))
    }
}

impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        // STREAM_SEEK_SET, _CUR and _END are 0, 1 and 2.
        let (by, from) = match to {
            SeekFrom::Start(v) => (i64::try_from(v).map_err(Error::other)?, 0),
            SeekFrom::Current(v) => (v, 1),
            SeekFrom::End(v) => (v, 2),
        };
        let mut at = 0u64;
        // SAFETY: `at` outlives the call.
        unsafe { self.0.Seek(by, STREAM_SEEK(from), Some(&raw mut at)) }.map_err(Error::other)?;
        Ok(at)
    }
}

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Provider {
    file: RefCell<Option<IStream>>,
    _use: Use,
}

impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, file: Ref<'_, IStream>, _mode: u32) -> Result<()> {
        let mut slot = self.file.try_borrow_mut().map_err(|_| E_UNEXPECTED)?;
        *slot = Some(file.ok()?.clone());
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(&self, side: u32, bitmap: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let file = self.file.try_borrow_mut().map_err(|_| E_UNEXPECTED)?.take().ok_or(E_UNEXPECTED)?;
        let picture = catch_unwind(AssertUnwindSafe(|| preview(std::io::BufReader::new(File(file)), side))).ok().flatten().ok_or(E_FAIL)?;
        let made = to_bitmap(&picture)?;
        // SAFETY: both were checked and the caller owns what they point to.
        unsafe {
            bitmap.write(made);
            alpha.write(WTSAT_ARGB);
        }
        Ok(())
    }
}

/// `p` as a Windows bitmap; its receiver frees it.
fn to_bitmap(p: &Picture) -> Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: p.width as i32,
            // Negative: the top row comes first.
            biHeight: -(p.height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: `info` and `bits` outlive the call; no device or file is named.
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }?;
    if bits.is_null() {
        return Err(E_FAIL.into());
    }
    // SAFETY: a 32-bit bitmap of this size holds width × height × 4 bytes, which is `bgra`'s length.
    unsafe { std::ptr::copy_nonoverlapping(p.bgra.as_ptr(), bits.cast::<u8>(), p.bgra.len()) };
    Ok(bitmap)
}

#[implement(IClassFactory)]
struct Factory {
    _use: Use,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<'_, IUnknown>, iid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if object.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: checked above.
        unsafe { object.write(std::ptr::null_mut()) };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let provider: IUnknown = Provider { file: RefCell::new(None), _use: Use::new() }.into();
        // SAFETY: `iid` and `object` were checked above.
        unsafe { provider.query(iid, object) }.ok()
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            IN_USE.fetch_add(1, Ordering::SeqCst);
        } else {
            IN_USE.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

/// Gives Windows the class that makes providers.
///
/// # Safety
/// As COM asks: `class` and `iid` point to GUIDs and `object` to a place for the answer.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(class: *const GUID, iid: *const GUID, object: *mut *mut c_void) -> HRESULT {
    if class.is_null() || iid.is_null() || object.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked above; the caller promises the rest.
    unsafe {
        object.write(std::ptr::null_mut());
        if *class != CLASS {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IUnknown = Factory { _use: Use::new() }.into();
        factory.query(iid, object)
    }
}

/// Whether Windows may unload the library.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if IN_USE.load(Ordering::SeqCst) == 0 { S_OK } else { S_FALSE }
}

#[cfg(test)]
mod tests;
