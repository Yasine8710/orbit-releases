//! What the taskbar shows besides windows: volume, Wi-Fi, battery, what is playing, and a few quick settings.
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
    WlanOpenHandle, WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_LWIN};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

// ---------------------------------------------------------------- volume

/// Speaker volume 0 to 100 and whether it is muted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    pub level: u32,
    pub muted: bool,
}

fn endpoint() -> Option<IAudioEndpointVolume> {
    // SAFETY: COM is initialised for this thread (a repeat call is harmless); the interfaces are owned wrappers released on drop.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let e: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let d = e.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

pub fn volume() -> Option<Volume> {
    let v = endpoint()?;
    // SAFETY: plain reads on a live endpoint interface.
    unsafe {
        let level = v.GetMasterVolumeLevelScalar().ok()?;
        let muted = v.GetMute().ok()?.as_bool();
        Some(Volume {
            level: (level * 100.0).round().clamp(0.0, 100.0) as u32,
            muted,
        })
    }
}

pub fn set_volume(level: u32) {
    if let Some(v) = endpoint() {
        // SAFETY: plain write on a live endpoint interface.
        unsafe {
            let _ = v.SetMasterVolumeLevelScalar(level.min(100) as f32 / 100.0, std::ptr::null());
        }
    }
}

pub fn set_mute(on: bool) {
    if let Some(v) = endpoint() {
        // SAFETY: plain write on a live endpoint interface.
        unsafe {
            let _ = v.SetMute(on, std::ptr::null());
        }
    }
}

// ---------------------------------------------------------------- Wi-Fi

#[derive(Debug, Clone, PartialEq)]
pub struct Wifi {
    pub ssid: String,
    /// Signal quality 0 to 100.
    pub signal: u32,
}

/// The Wi-Fi network this PC is connected to, or None (no adapter, or not connected).
pub fn wifi() -> Option<Wifi> {
    // SAFETY: the Wlan client handle, the interface list and the connection attributes are closed or freed on every path; the
    // attribute buffer is only read while it is alive.
    unsafe {
        let mut version = 0u32;
        let mut client = HANDLE::default();
        if WlanOpenHandle(2, None, &mut version, &mut client) != 0 {
            return None;
        }
        let mut result = None;
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(client, None, &mut list) == 0 && !list.is_null() {
            let n = (*list).dwNumberOfItems as usize;
            let items = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), n);
            for info in items {
                let mut size = 0u32;
                let mut data: *mut std::ffi::c_void = std::ptr::null_mut();
                let rc = WlanQueryInterface(
                    client,
                    &info.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    None,
                    &mut size,
                    &mut data,
                    None,
                );
                if rc == 0 && !data.is_null() {
                    let attrs = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    let ssid = &attrs.wlanAssociationAttributes.dot11Ssid;
                    let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
                    if len > 0 {
                        result = Some(Wifi {
                            ssid: String::from_utf8_lossy(&ssid.ucSSID[..len]).to_string(),
                            signal: attrs.wlanAssociationAttributes.wlanSignalQuality,
                        });
                    }
                    WlanFreeMemory(data);
                }
                if result.is_some() {
                    break;
                }
            }
            WlanFreeMemory(list as *const _);
        }
        let _ = WlanCloseHandle(client, None);
        result
    }
}

// ---------------------------------------------------------------- battery

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: u32,
    pub charging: bool,
}

/// The battery, or None on a PC without one.
pub fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes into a local struct.
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    // BatteryFlag 128: no battery. BatteryLifePercent 255: unknown.
    if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery {
        percent: s.BatteryLifePercent as u32,
        charging: s.ACLineStatus == 1,
    })
}

// ---------------------------------------------------------------- Start menu and the Windows taskbar

/// Opens the Start menu, the way pressing the Windows key does.
pub fn open_start() {
    // SAFETY: sends a key press and release.
    unsafe {
        keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn taskbar_data() -> APPBARDATA {
    // SAFETY: looks up a top-level window by class name.
    let hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.unwrap_or_default();
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    }
}

/// True while the Windows taskbar is set to hide itself.
pub fn taskbar_autohide() -> bool {
    let mut d = taskbar_data();
    // SAFETY: shell call with a correctly sized APPBARDATA.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) } as u32;
    state & ABS_AUTOHIDE != 0
}

/// Sets the Windows taskbar to hide itself or to stay, keeping its other state (always on top).
pub fn set_taskbar_autohide(on: bool) {
    let mut d = taskbar_data();
    // SAFETY: shell calls with a correctly sized APPBARDATA.
    unsafe {
        let state = SHAppBarMessage(ABM_GETSTATE, &mut d) as u32;
        let next = if on {
            state | ABS_AUTOHIDE
        } else {
            state & !ABS_AUTOHIDE
        };
        d.lParam = LPARAM(next as isize);
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
}

/// The Windows taskbar windows: the main one and one per extra screen.
fn taskbar_windows() -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
    let mut out = Vec::new();
    // SAFETY: looks up top-level windows by class name; nothing is dereferenced.
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            out.push(h);
        }
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
            if h.0.is_null() || out.len() > 16 {
                break;
            }
            out.push(h);
            after = Some(h);
        }
    }
    out
}

/// Shows or hides the Windows taskbar itself (on top of auto-hide, which still slides it in at the screen edge). Explorer shows it
/// again when it restarts, so a hidden taskbar can never be lost for good.
pub fn set_taskbar_shown(show: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNA};
    for h in taskbar_windows() {
        // SAFETY: shows or hides a window owned by Explorer; no memory is touched.
        unsafe {
            let _ = ShowWindow(h, if show { SW_SHOWNA } else { SW_HIDE });
        }
    }
}

/// True when a taskbar window is on screen.
pub fn taskbar_visible() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    // SAFETY: a read of window state.
    taskbar_windows()
        .into_iter()
        .any(|h| unsafe { IsWindowVisible(h).as_bool() })
}

/// Opens one page of Windows Settings. Only the pages the bar links to are allowed, so a page can never make Orbit run anything else.
pub fn open_settings(page: &str) -> bool {
    let uri = match page {
        "network-wifi" => "ms-settings:network-wifi",
        "batterysaver" => "ms-settings:batterysaver",
        "sound" => "ms-settings:sound",
        "bluetooth" => "ms-settings:bluetooth",
        _ => return false,
    };
    let u: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the buffer is NUL-terminated and outlives the call.
    let r = unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(u.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    r.0 as isize > 32
}

/// The system "done" sound, for the timer.
pub fn beep() {
    // SAFETY: plain call.
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(
            windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK,
        );
    }
}

// ---------------------------------------------------------------- quick settings in the registry

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const NOTIFY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications");

fn get_dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    // SAFETY: opens a key, reads one DWORD into a local, closes the key.
    unsafe {
        let mut k = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_READ,
            None,
            &mut k,
            None,
        )
        .is_err()
        {
            return None;
        }
        let mut v = 0u32;
        let mut size = 4u32;
        let rc = RegQueryValueExW(
            k,
            name,
            None,
            None,
            Some(&mut v as *mut u32 as *mut u8),
            Some(&mut size),
        );
        let _ = RegCloseKey(k);
        rc.is_ok().then_some(v)
    }
}

fn set_dword(key: PCWSTR, name: PCWSTR, v: u32) -> bool {
    // SAFETY: opens a key, writes one DWORD from a local, closes the key.
    unsafe {
        let mut k = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut k,
            None,
        )
        .is_err()
        {
            return false;
        }
        let bytes = v.to_le_bytes();
        let ok = RegSetValueExW(k, name, None, REG_DWORD, Some(&bytes)).is_ok();
        let _ = RegCloseKey(k);
        ok
    }
}

/// Windows dark mode for apps and for the system (taskbar, Start).
pub fn dark_mode() -> bool {
    get_dword(PERSONALIZE, w!("AppsUseLightTheme")) == Some(0)
}

pub fn set_dark_mode(on: bool) {
    let v = if on { 0 } else { 1 };
    set_dword(PERSONALIZE, w!("AppsUseLightTheme"), v);
    set_dword(PERSONALIZE, w!("SystemUsesLightTheme"), v);
    // Tells running apps the theme changed.
    let mut r = 0usize;
    // SAFETY: broadcasts a settings-changed message with a NUL-terminated name that outlives the call.
    unsafe {
        let name: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(name.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            Some(&mut r),
        );
    }
}

/// True while notification banners are allowed. Switching them off is the "do not disturb" of the bar.
pub fn notifications_on() -> bool {
    get_dword(NOTIFY, w!("ToastEnabled")) != Some(0)
}

pub fn set_notifications(on: bool) {
    set_dword(NOTIFY, w!("ToastEnabled"), on as u32);
}
