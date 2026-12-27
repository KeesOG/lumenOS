//! Vendor edge (D78): where the vendor's Wi-Fi supplicant takes commands, read from the script that starts it.
//!
//! Android starts the supplicant for its interface ([`SUPPLICANT`], or [`SUPPLICANT_AIDL`] since 13); its command line names the global control
//! socket (`-g@android:<name>`: a socket the script's `socket` line asks init to make), and that line's group is who
//! may use it. Lumen's Wi-Fi service is given that group, so it reaches the socket the vendor's way.
use std::path::PathBuf;

use crate::{Names, SOCKET_DIR, Scripts, Service};

/// The interface Android's Wi-Fi stack starts the supplicant through.
pub const SUPPLICANT: &str = "android.hardware.wifi.supplicant@1.0::ISupplicant";
/// The same since Android 13, as the service manager names it.
pub const SUPPLICANT_AIDL: &str = "android.hardware.wifi.supplicant.ISupplicant/default";

/// The vendor service that serves the supplicant.
pub fn supplicant(scripts: &Scripts) -> Option<&Service> {
    scripts.serving(&format!("aidl/{SUPPLICANT_AIDL}")).or_else(|| scripts.serving(&format!("{SUPPLICANT}/default")))
}

/// The global control socket from a supplicant command line: `-g<path>`, or `-g@android:<name>` (a socket init
/// made, in [`SOCKET_DIR`]). Also `-g <arg>`.
pub fn global_control(argv: &[String]) -> Option<PathBuf> {
    android_name(argv).map_or_else(
        || {
            let arg = g_arg(argv)?;
            arg.starts_with('/').then(|| PathBuf::from(arg))
        },
        |name| Some(PathBuf::from(SOCKET_DIR).join(name)),
    )
}

/// The group the vendor gives the supplicant's control socket: who may command it. None: no supplicant, its
/// control socket is not one its script makes, or the socket names no group.
pub fn control_group(scripts: &Scripts, names: &Names) -> Option<u32> {
    let svc = supplicant(scripts)?;
    let name = android_name(&svc.argv)?;
    let sock = svc.sockets.iter().find(|s| s.name == name)?;
    names.id(sock.group.as_deref()?)
}

fn g_arg(argv: &[String]) -> Option<&str> {
    let mut it = argv.iter();
    loop {
        let a = it.next()?;
        if a == "-g" {
            return it.next().map(String::as_str);
        }
        if let Some(v) = a.strip_prefix("-g") {
            return Some(v);
        }
    }
}

fn android_name(argv: &[String]) -> Option<&str> {
    let name = g_arg(argv)?.strip_prefix("@android:")?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_supplicant_of_either_kind() {
        let of = |interface: &str| {
            let mut s = Scripts::default();
            let text = format!(
                "service other /vendor/bin/x\nservice wpa /vendor/bin/hw/wpa_supplicant -g@android:wpa_wlan0\n \
                 {interface}\n socket wpa_wlan0 dgram 660 wifi wifi\n disabled\n"
            );
            s.parse("/vendor/etc/init/x.rc", &text);
            (supplicant(&s).map(|s| s.name.clone()), control_group(&s, &Names::android()))
        };
        let found = (Some("wpa".to_string()), Names::android().id("wifi"));
        assert!(found.1.is_some());
        assert_eq!(of("interface aidl android.hardware.wifi.supplicant.ISupplicant/default"), found);
        assert_eq!(of("interface android.hardware.wifi.supplicant@1.0::ISupplicant default"), found);
        assert_eq!(of("interface aidl vendor.x.ISupplicant/default"), (None, None));
    }

    #[test]
    fn control_socket_from_command_line() {
        let p = |s| global_control(&v(s));
        assert_eq!(p("/vendor/bin/hw/wpa_supplicant -g@android:wpa_wlan0"), Some("/dev/socket/wpa_wlan0".into()));
        assert_eq!(p("wpa_supplicant -O x -g /run/wpa"), Some("/run/wpa".into()));
        for broken in ["wpa_supplicant", "wpa_supplicant -g", "w -g@android:", "w -g@android:../x", "w -grel"] {
            assert_eq!(p(broken), None, "{broken}");
        }
    }
}
