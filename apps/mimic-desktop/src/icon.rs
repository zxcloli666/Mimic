use flate2::read::ZlibDecoder;
use std::io::Read;
use tao::window::Icon;

const WINDOW_ICON_SIZE: u32 = 64;
const WINDOW_ICON_RGBA_ZLIB: &[u8] = include_bytes!("../../../assets/icons/mimic_64_rgba.zlib");

#[cfg(target_os = "macos")]
const MACOS_DOCK_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/mimic_256.png");

pub fn load_window_icon() -> Option<Icon> {
    let expected_len = (WINDOW_ICON_SIZE * WINDOW_ICON_SIZE * 4) as usize;
    let mut decoder = ZlibDecoder::new(WINDOW_ICON_RGBA_ZLIB);
    let mut rgba = Vec::with_capacity(expected_len);
    if decoder.read_to_end(&mut rgba).is_err() || rgba.len() != expected_len {
        return None;
    }
    Icon::from_rgba(rgba, WINDOW_ICON_SIZE, WINDOW_ICON_SIZE).ok()
}

#[cfg(target_os = "macos")]
pub fn set_macos_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(MACOS_DOCK_ICON_PNG);
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    unsafe {
        app.setApplicationIconImage(Some(&image));
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_macos_dock_icon() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_window_icon() {
        assert!(load_window_icon().is_some());
    }
}
