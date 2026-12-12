//! Wi-Fi networks in range, the Wi-Fi and Bluetooth radios (on or off), and the paired Bluetooth devices.
use windows::core::PCWSTR;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, wlan_connection_mode_profile, WlanCloseHandle, WlanConnect,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// A Wi-Fi network in range.
#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    pub ssid: String,
    /// Signal quality 0 to 100.
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    /// Windows has a saved profile for it, so it can be joined without a password.
    pub known: bool,
}

/// Runs `f` with an open WLAN client handle and the first Wi-Fi adapter. None when there is no adapter.
fn with_adapter<T>(f: impl FnOnce(HANDLE, &windows::core::GUID) -> Option<T>) -> Option<T> {
    // SAFETY: the client handle and the interface list are closed or freed on every path, and `f` only runs while they are alive.
    unsafe {
        let mut version = 0u32;
        let mut client = HANDLE::default();
        if WlanOpenHandle(2, None, &mut version, &mut client) != 0 {
            return None;
        }
        let mut result = None;
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(client, None, &mut list) == 0 && !list.is_null() {
            if (*list).dwNumberOfItems > 0 {
                let guid = (*list).InterfaceInfo[0].InterfaceGuid;
                result = f(client, &guid);
            }
            WlanFreeMemory(list as *const _);
        }
        let _ = WlanCloseHandle(client, None);
        result
    }
}

/// The networks Windows currently knows to be in range, strongest first, the connected one on top.
pub fn networks() -> Vec<Network> {
    with_adapter(|client, guid| {
        // SAFETY: the list Windows returns is read while alive and freed; its entries are read through a slice of the reported
        // length.
        unsafe {
            let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(client, guid, 0, None, &mut list) != 0 || list.is_null()
            {
                return None;
            }
            let n = (*list).dwNumberOfItems as usize;
            let items = std::slice::from_raw_parts((*list).Network.as_ptr(), n);
            let mut out: Vec<Network> = Vec::new();
            for it in items {
                let len = (it.dot11Ssid.uSSIDLength as usize).min(it.dot11Ssid.ucSSID.len());
                if len == 0 {
                    continue;
                }
                let net = Network {
                    ssid: String::from_utf8_lossy(&it.dot11Ssid.ucSSID[..len]).to_string(),
                    signal: it.wlanSignalQuality,
                    secured: it.bSecurityEnabled.as_bool(),
                    connected: it.dwFlags & 1 != 0,
                    known: it.dwFlags & 2 != 0,
                };
                match out.iter_mut().find(|o| o.ssid == net.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(net.signal);
                        o.connected |= net.connected;
                        o.known |= net.known;
                    }
                    None => out.push(net),
                }
            }
            WlanFreeMemory(list as *const _);
            out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
            Some(out)
        }
    })
    .unwrap_or_default()
}

/// Joins a network Windows already has a saved profile for (the profile has the network's name). Returns whether Windows accepted
/// the request; the connection itself takes a moment.
pub fn connect(ssid: &str) -> bool {
    let profile: Vec<u16> = ssid.encode_utf16().chain(std::iter::once(0)).collect();
    with_adapter(|client, guid| {
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(profile.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_any,
            dwFlags: 0,
        };
        // SAFETY: the parameters and the profile buffer outlive the call; the handle and the adapter are alive.
        Some(unsafe { WlanConnect(client, guid, &params, None) } == 0)
    })
    .unwrap_or(false)
}

/// Whether the Wi-Fi and Bluetooth radios are on (None: this PC has no such radio, or Windows does not let Orbit see it).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

fn init() {
    // SAFETY: COM is initialised for this thread (a repeat call is harmless).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn radios() -> Radios {
    init();
    let mut out = Radios::default();
    let Some(list) = Radio::GetRadiosAsync().ok().and_then(|a| a.join().ok()) else {
        return out;
    };
    for r in list {
        let on = r.State().ok().map(|s| s == RadioState::On);
        match r.Kind() {
            Ok(RadioKind::WiFi) => out.wifi = on,
            Ok(RadioKind::Bluetooth) => out.bluetooth = on,
            _ => {}
        }
    }
    out
}

/// Turns the `wifi` or `bluetooth` radio on or off. Windows asks the user for permission the first time.
pub fn set_radio(kind: &str, on: bool) -> bool {
    init();
    let want = match kind {
        "wifi" => RadioKind::WiFi,
        "bluetooth" => RadioKind::Bluetooth,
        _ => return false,
    };
    if Radio::RequestAccessAsync()
        .ok()
        .and_then(|a| a.join().ok())
        .is_none_or(|s| s != RadioAccessStatus::Allowed)
    {
        return false;
    }
    let Some(list) = Radio::GetRadiosAsync().ok().and_then(|a| a.join().ok()) else {
        return false;
    };
    let state = if on { RadioState::On } else { RadioState::Off };
    let mut done = false;
    for r in list {
        if r.Kind().is_ok_and(|k| k == want) {
            done |= r
                .SetStateAsync(state)
                .ok()
                .and_then(|a| a.join().ok())
                .is_some_and(|s| s == RadioAccessStatus::Allowed);
        }
    }
    done
}

/// A paired Bluetooth device.
#[derive(Debug, Clone, PartialEq)]
pub struct BtDevice {
    pub name: String,
    pub connected: bool,
}

pub fn bluetooth_devices() -> Vec<BtDevice> {
    init();
    let Ok(selector) = BluetoothDevice::GetDeviceSelectorFromPairingState(true) else {
        return Vec::new();
    };
    let Some(infos) = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .ok()
        .and_then(|a| a.join().ok())
    else {
        return Vec::new();
    };
    let mut out: Vec<BtDevice> = Vec::new();
    for info in infos {
        let name = info.Name().map(|n| n.to_string()).unwrap_or_default();
        if name.trim().is_empty() {
            continue;
        }
        let connected = info
            .Id()
            .ok()
            .and_then(|id| BluetoothDevice::FromIdAsync(&id).ok())
            .and_then(|a| a.join().ok())
            .and_then(|d| d.ConnectionStatus().ok())
            .is_some_and(|s| s == BluetoothConnectionStatus::Connected);
        out.push(BtDevice { name, connected });
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
    out
}
