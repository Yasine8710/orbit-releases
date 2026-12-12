//! One running Orbit. A second launch asks the first to open Settings, then exits.
use windows::core::w;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE,
};

/// True when this process is the only Orbit. When another is running it is asked to open Settings and false is returned.
pub fn claim() -> bool {
    // SAFETY: the mutex handle is intentionally kept for the life of the process; the event handle is closed after use.
    unsafe {
        let h = CreateMutexW(None, true, w!("Local\\orbit-rs-single-instance"));
        std::mem::forget(h);
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        if let Ok(e) = OpenEventW(
            EVENT_MODIFY_STATE,
            false,
            w!("Local\\orbit-rs-open-settings"),
        ) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
        }
        false
    }
}

/// Calls `on_ask` each time a second launch asks this instance to open Settings. Runs on its own thread.
pub fn serve(on_ask: impl Fn() + Send + 'static) {
    // SAFETY: the event handle lives as long as the thread; it is passed as a plain integer so the closure is Send.
    let raw = unsafe { CreateEventW(None, false, false, w!("Local\\orbit-rs-open-settings")) };
    let Ok(h) = raw else { return };
    let addr = h.0 as isize;
    std::thread::spawn(move || {
        let h = HANDLE(addr as *mut _);
        // SAFETY: waits on the event created above.
        while unsafe { WaitForSingleObject(h, INFINITE) } == WAIT_OBJECT_0 {
            on_ask();
        }
    });
}
