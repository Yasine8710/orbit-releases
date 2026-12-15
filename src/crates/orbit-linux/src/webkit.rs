//! WebKitGTK settings made before GTK starts (Windows: WebView2's browser switches in orbit-app).

/// Turns off WebKitGTK's DMA-BUF renderer unless the user set the variable. It is the known cause of blank web views on
/// NVIDIA drivers and in VMs, and without a GPU it rendered through llvmpipe: Orbit used 568 MB after a few actions
/// instead of 149 MB (Windows: 145 MB). Call first thing in `main`, before any thread exists.
pub fn prepare() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // Edition 2021: set_var is safe; no other thread exists yet.
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}
