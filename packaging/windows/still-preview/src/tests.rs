use std::io::{Cursor, Write};

use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
use windows::Win32::UI::Shell::SHCreateMemStream;

use super::*;

/// A PNG `w` by `h` of one colour.
fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&rgba.repeat((w * h) as usize)).unwrap();
    out
}

fn still(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

#[test]
fn the_small_picture_is_used_until_a_larger_one_is_needed() {
    let file = still(&[("thumb.png", &png(256, 128, RED)), ("composite/preview.png", &png(1000, 500, BLUE))]);
    let small = preview(Cursor::new(&file), 96).unwrap();
    assert_eq!((small.width, small.height, &small.bgra[..4]), (96, 48, &[0, 0, 255, 255][..]));
    let large = preview(Cursor::new(&file), 768).unwrap();
    assert_eq!((large.width, large.height, &large.bgra[..4]), (768, 384, &[255, 0, 0, 255][..]));
    // Never enlarged.
    let only = preview(Cursor::new(still(&[("thumb.png", &png(20, 10, RED))])), 256).unwrap();
    assert_eq!((only.width, only.height), (20, 10));
}

#[test]
fn colours_are_multiplied_by_their_alpha() {
    let file = still(&[("thumb.png", &png(4, 4, [255, 128, 0, 128]))]);
    assert_eq!(preview(Cursor::new(file), 4).unwrap().bgra[..4], [0, 64, 128, 128]);
}

#[test]
fn damaged_and_hostile_files_have_no_preview() {
    let whole = still(&[("thumb.png", &png(64, 64, RED))]);
    for cut in [0, 1, 30, whole.len() / 2, whole.len() - 1] {
        assert_eq!(preview(Cursor::new(&whole[..cut]), 96), None);
    }
    assert_eq!(preview(Cursor::new(still(&[("other.png", &png(4, 4, RED))])), 96), None);
    assert_eq!(preview(Cursor::new(still(&[("thumb.png", b"not a picture")])), 96), None);
    // A picture that says it is far larger than its data.
    let mut huge = png(8, 8, RED);
    huge[16..24].copy_from_slice(&[0, 0, 255, 255, 0, 0, 255, 255]);
    assert_eq!(preview(Cursor::new(still(&[("thumb.png", &huge)])), 96), None);
    // Every single changed byte is survived.
    for i in 0..whole.len() {
        let mut bent = whole.clone();
        bent[i] ^= 0xFF;
        let _ = preview(Cursor::new(bent), 32);
    }
}

#[test]
fn windows_gets_a_bitmap_through_com() {
    let file = still(&[("thumb.png", &png(200, 100, RED))]);
    let mut factory: *mut c_void = std::ptr::null_mut();
    // SAFETY: every pointer is to a live local; the objects are released when dropped.
    unsafe {
        assert_eq!(DllGetClassObject(&GUID::zeroed(), &IClassFactory::IID, &mut factory), CLASS_E_CLASSNOTAVAILABLE);
        DllGetClassObject(&CLASS, &IClassFactory::IID, &mut factory).unwrap();
        let factory = IClassFactory::from_raw(factory);
        let provider: IThumbnailProvider = factory.CreateInstance(None).unwrap();
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        let (mut bitmap, mut alpha) = (HBITMAP::default(), WTS_ALPHATYPE::default());
        assert!(provider.GetThumbnail(96, &mut bitmap, &mut alpha).is_err(), "no file yet");
        provider.cast::<IInitializeWithStream>().unwrap().Initialize(&SHCreateMemStream(Some(&file)).unwrap(), 0).unwrap();
        provider.GetThumbnail(96, &mut bitmap, &mut alpha).unwrap();
        let mut made = BITMAP::default();
        assert!(GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut made).cast())) > 0);
        assert_eq!((made.bmWidth, made.bmHeight, made.bmBitsPixel, alpha), (96, 48, 32, WTSAT_ARGB));
        assert!(DeleteObject(bitmap.into()).as_bool());
        drop((provider, factory));
    }
    assert_eq!(DllCanUnloadNow(), S_OK);
}
