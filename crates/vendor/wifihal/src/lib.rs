//! Vendor edge (D78): speaks Android's interfaces to the vendor's code; Lumen asks it in Lumen's terms.
//!
//! The Wi-Fi chip's power, through the vendor's Wi-Fi HAL (D76): `android.hardware.wifi.IWifi` (AIDL, phones that came
//! with Android 14 and newer) where the phone declares it, else `android.hardware.wifi@1.0::IWifi` (HIDL, every Treble
//! phone before). Both mean the same: [`Chip::power_on`] is `IWifi::start`, which loads the vendor's firmware and driver state its own
//! way and makes the network interface (`wlan0`); [`Chip::power_off`] is `IWifi::stop` (what the chip does then is the
//! vendor's: MediaTek's HAL stops its own work and leaves the chip powered and `wlan0` in place). The HAL starts on
//! demand: asking its manager for it is what starts it (D3).
//!
//! The reply is the HAL's (foreign): read through the binder crate's checked reader, a `WifiStatus` struct
//! (`uint32 code`, then a `string description`) taken apart with checked reads only; in AIDL a refusal is a service's own
//! error in the reply's status. Source: AOSP `hardware/interfaces/wifi/aidl` (`IWifi.aidl`, `default/wifi.cpp`; the same
//! methods in Android 14 and main).
use std::time::Duration;

use binder::driver::{Error, Remote};
use binder::parcel::{Parcel, Reader};
use binder::{aidl, hidl};

mod supplicant;
pub use supplicant::{Supplicant, sleep_filter};

const IWIFI: &str = "android.hardware.wifi@1.0::IWifi";
const INSTANCE: &str = "default";
const IWIFI_AIDL: &str = "android.hardware.wifi.IWifi";

/// The methods used, by their place in the interface (both kinds number them from 1).
struct Methods {
    is_started: u32,
    start: u32,
    stop: u32,
}
/// `IWifi` 1.0: registerEventCallback, isStarted, start, stop.
const HIDL: Methods = Methods { is_started: 2, start: 3, stop: 4 };
/// `IWifi` in AIDL: getChip, getChipIds, isStarted, registerEventCallback, start, stop.
const AIDL: Methods = Methods { is_started: 3, start: 5, stop: 6 };
/// How long a HAL that starts on demand may take to register.
const START_TIME: Duration = Duration::from_secs(5);
/// `WifiStatusCode::SUCCESS`.
const SUCCESS: u32 = 0;
/// The `WifiStatus` struct: `code` at 0, the `description` string's header at 8 (pointer, then its length at 16).
const STATUS_SIZE: usize = 24;
const DESC_LEN_AT: usize = 16;

/// Which of the chip's network interfaces is for joining networks. A driver may make more (`p2p0`, `wifi-aware0`:
/// Qualcomm, Samsung); the vendor names its own, else it is `wlan0`, as Android's Wi-Fi HAL has it.
pub fn station(made: &[String]) -> Option<&String> {
    let named = vendorrc::props::prop("wifi.interface");
    pick(made, named.as_deref())
}

fn pick<'a>(made: &'a [String], named: Option<&str>) -> Option<&'a String> {
    let is = |n: &str| made.iter().find(|m| *m == n);
    named.and_then(is).or_else(|| is("wlan0")).or(made.first())
}

/// The Wi-Fi chip, through the vendor's HAL.
pub struct Chip {
    hal: Remote,
    manager: Manager,
}

/// Whose HAL it is: the manager's connection stays open as long as the HAL is used.
enum Manager {
    Hidl { _open: hidl::ServiceManager },
    Aidl(aidl::ServiceManager),
}

/// What the HAL answered, in words: its status code and description.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Wi-Fi HAL: {}", self.0)
    }
}

impl Chip {
    /// The vendor's Wi-Fi HAL, started if it is not running. None: this phone declares no Wi-Fi HAL.
    pub fn open() -> Result<Option<Chip>, String> {
        if let Some((sm, hal)) = declared(&format!("{IWIFI_AIDL}/{INSTANCE}"), START_TIME)? {
            return Ok(Some(Chip { hal, manager: Manager::Aidl(sm) }));
        }
        let sm = hidl::ServiceManager::open().map_err(|e| format!("hwbinder: {e}"))?;
        let hal = sm.wait_for(IWIFI, INSTANCE, START_TIME).map_err(|e| format!("{IWIFI}: {e}"))?;
        Ok(hal.map(|hal| Chip { hal, manager: Manager::Hidl { _open: sm } }))
    }

    /// Whether the chip is powered (the HAL started it).
    pub fn is_on(&self) -> Result<bool, String> {
        let r = self.call(self.methods().is_started)?;
        let mut p = r.reader();
        match self.manager {
            Manager::Hidl { .. } => p.hidl_status(),
            Manager::Aidl(_) => p.aidl_status(),
        }
        .map_err(|e| e.to_string())?;
        p.bool().map_err(|e| e.0)
    }

    /// Powers the chip and makes its network interface.
    pub fn power_on(&self) -> Result<Result<(), Refused>, String> {
        self.status_call(self.methods().start)
    }

    /// Stops the HAL's use of the chip (powering it down is the vendor's choice).
    pub fn power_off(&self) -> Result<Result<(), Refused>, String> {
        self.status_call(self.methods().stop)
    }

    fn methods(&self) -> &'static Methods {
        match self.manager {
            Manager::Hidl { .. } => &HIDL,
            Manager::Aidl(_) => &AIDL,
        }
    }

    fn call(&self, code: u32) -> Result<binder::driver::Reply<'_>, String> {
        let (name, request) = match &self.manager {
            Manager::Hidl { .. } => (IWIFI, Parcel::hidl(IWIFI)),
            Manager::Aidl(sm) => (IWIFI_AIDL, Parcel::aidl(sm.wire, IWIFI_AIDL)),
        };
        self.hal
            .call(code, &request, false)
            .map_err(|e: Error| format!("{name} call {code}: {e}"))?
            .ok_or_else(|| format!("{name} call {code}: no reply"))
    }

    fn status_call(&self, code: u32) -> Result<Result<(), Refused>, String> {
        let r = self.call(code)?;
        let mut p = r.reader();
        match self.manager {
            Manager::Hidl { .. } => {
                p.hidl_status().map_err(|e| e.to_string())?;
                status(&mut p)
            }
            Manager::Aidl(_) => aidl_answer(&mut p),
        }
    }
}

/// The AIDL service `name`, started if it is not running, with its manager. None: this phone does not declare it
/// (or has no such manager, before Android 11).
fn declared(name: &str, wait: Duration) -> Result<Option<(aidl::ServiceManager, Remote)>, String> {
    let Ok(sm) = aidl::ServiceManager::for_device("/dev/binder", &vendorrc::prop) else { return Ok(None) };
    if !sm.is_declared(name).unwrap_or(false) {
        return Ok(None);
    }
    let (service, _) = sm
        .wait_for(name, wait)
        .map_err(|e| format!("{name}: {e}"))?
        .ok_or_else(|| format!("{name}: declared, not running after {} s", wait.as_secs()))?;
    Ok(Some((sm, service)))
}

/// An AIDL reply without a value: the HAL's own refusal apart from a call that went wrong.
fn aidl_answer(p: &mut Reader) -> Result<Result<(), Refused>, String> {
    match p.aidl_status() {
        Ok(()) => Ok(Ok(())),
        Err(Error::Exception(aidl::EX_SERVICE_SPECIFIC, why)) => Ok(Err(Refused(why))),
        Err(e) => Err(e.to_string()),
    }
}

/// A `WifiStatus` from a reply: Ok for SUCCESS, else the code and the HAL's words.
fn status(p: &mut Reader) -> Result<Result<(), Refused>, String> {
    let st = p.buffer().map_err(|e| e.0)?;
    let code = word(st, 0).ok_or("WifiStatus: short struct")?;
    if st.len() < STATUS_SIZE {
        return Err(format!("WifiStatus: {} bytes, not {STATUS_SIZE}", st.len()));
    }
    if code == SUCCESS {
        return Ok(Ok(()));
    }
    let len = word(st, DESC_LEN_AT).ok_or("WifiStatus: short struct")? as usize;
    let why = match p.buffer() {
        Ok(b) => String::from_utf8_lossy(b.get(..len).unwrap_or(b)).trim_end_matches('\0').to_string(),
        Err(_) => String::new(),
    };
    Ok(Err(Refused(format!("status {code}: {why}"))))
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    let w = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([*w.first()?, *w.get(1)?, *w.get(2)?, *w.get(3)?]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_for_joining_is_not_the_first_by_name() {
        let made = ["p2p0", "wifi-aware0", "wlan0", "wlan1"].map(String::from);
        assert_eq!(pick(&made, None).unwrap(), "wlan0");
        assert_eq!(pick(&made, Some("wlan1")).unwrap(), "wlan1");
        assert_eq!(pick(&made, Some("gone0")).unwrap(), "wlan0");
        assert_eq!(pick(&["wlp1s0".to_string()], None).unwrap(), "wlp1s0");
        assert!(pick(&[], Some("wlan0")).is_none());
    }

    #[test]
    fn an_aidl_answer() {
        let of = |p: Parcel| aidl_answer(&mut p.reader());
        assert_eq!(of(Parcel::aidl_ok()), Ok(Ok(())));
        let busy = Parcel::aidl_error(aidl::EX_SERVICE_SPECIFIC, "HAL is stopping", 5);
        assert_eq!(of(busy), Ok(Err(Refused("service error 5: HAL is stopping".into()))));
        assert!(of(Parcel::aidl_exception(aidl::EX_ILLEGAL_STATE, "no")).is_err(), "not the HAL's refusal");
        assert!(of(Parcel::new()).is_err(), "nothing in it");
    }

    #[test]
    fn words_of_a_status_struct() {
        let mut s = [0u8; STATUS_SIZE];
        s[0] = 9;
        s[DESC_LEN_AT] = 4;
        assert_eq!(word(&s, 0), Some(9));
        assert_eq!(word(&s, DESC_LEN_AT), Some(4));
        assert_eq!(word(&s, STATUS_SIZE - 3), None, "a word past the end");
        assert_eq!(word(&[], 0), None);
        assert_eq!(word(&s, usize::MAX), None, "no overflow");
    }
}
