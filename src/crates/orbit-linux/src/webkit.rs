//! WebKitGTK settings: those made before GTK starts (Windows: WebView2's browser switches in orbit-app), and one its Rust
//! binding does not have yet.
use gio::glib::{self, prelude::*};
use std::ffi::{c_char, c_int, c_void, CStr};

/// Turns off WebKitGTK's DMA-BUF renderer unless the user set the variable. It is the known cause of blank web views on
/// NVIDIA drivers and in VMs, and without a GPU it rendered through llvmpipe: Orbit used 568 MB after a few actions
/// instead of 149 MB (Windows: 145 MB). Call first thing in `main`, before any thread exists.
pub fn prepare() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // Edition 2021: set_var is safe; no other thread exists yet.
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

// WebKitGTK 2.42 or newer.
#[link(name = "webkit2gtk-4.1")]
extern "C" {
    fn webkit_settings_get_all_features() -> *mut c_void;
    fn webkit_feature_list_get_length(list: *mut c_void) -> usize;
    fn webkit_feature_list_get(list: *mut c_void, index: usize) -> *mut c_void;
    fn webkit_feature_list_unref(list: *mut c_void);
    fn webkit_feature_get_identifier(feature: *mut c_void) -> *const c_char;
    fn webkit_settings_set_feature_enabled(settings: *mut c_void, feature: *mut c_void, on: c_int);
}

/// Lets a hidden page open the microphone. WebKit otherwise keeps the request waiting until the page's window has the
/// focus, which the recorder page never gets. Whether the page may use the microphone is still the permission handler's say.
pub fn allow_hidden_microphone(settings: &impl IsA<glib::Object>) {
    let settings = settings.upcast_ref::<glib::Object>();
    if settings.type_().name() != "WebKitSettings" {
        return;
    }
    // SAFETY: the settings object is checked above, the list is ours until the unref and its items live as long as it does.
    unsafe {
        let list = webkit_settings_get_all_features();
        for i in 0..webkit_feature_list_get_length(list) {
            let f = webkit_feature_list_get(list, i);
            if CStr::from_ptr(webkit_feature_get_identifier(f)) == c"GetUserMediaRequiresFocus" {
                webkit_settings_set_feature_enabled(settings.as_ptr().cast(), f, 0);
            }
        }
        webkit_feature_list_unref(list);
    }
}
