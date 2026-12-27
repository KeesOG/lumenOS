//! The vendor's fstab (Android's `fstab.<hardware>`): which partitions the vendor mounts where. Lumen reads it for
//! the partitions of the maker's own: its data (calibration, the phone's MAC addresses: MediaTek nvdata/nvcfg/protect,
//! Qualcomm persist, Samsung efs) and its chips' firmware (Qualcomm's modem and DSP), which it mounts read-only for
//! the vendor's drivers and helpers (D79).
//!
//! The file is the vendor's (foreign): malformed lines are skipped, never a panic.
use std::path::{Path, PathBuf};

/// Where Android looks for the fstab, by hardware name.
const DIRS: [&str; 2] = ["/odm/etc", "/vendor/etc"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The partition's name (`nvdata`), from a `…/by-name/<name>` device.
    pub partition: String,
    pub mount_point: String,
    pub fs_type: String,
    /// Never written on Android either (`ro`): firmware.
    pub fixed: bool,
    /// The filesystem's own mount options.
    pub options: String,
}

/// The vendor's fstab, found by the hardware names (`ro.hardware`, `ro.boot.hardware.platform`, as Android's
/// init tries them).
pub fn find(hardware: &[&str]) -> Option<PathBuf> {
    find_in(Path::new("/"), hardware)
}

/// As [`find`] with the phone's partitions under `root`.
pub fn find_in(root: &Path, hardware: &[&str]) -> Option<PathBuf> {
    DIRS.iter()
        .flat_map(|d| hardware.iter().map(move |h| root.join(d.trim_start_matches('/')).join(format!("fstab.{h}"))))
        .find(|p| p.is_file())
}

/// The places Android itself mounts, by their first folder: not the maker's own. (A maker's lie elsewhere in the
/// root, or in a folder of these three.)
const ANDROIDS: [&str; 30] = [
    "acct",
    "apex",
    "bin",
    "boot",
    "cache",
    "config",
    "data",
    "data_mirror",
    "debug_ramdisk",
    "dev",
    "etc",
    "init",
    "init_boot",
    "linkerconfig",
    "lumen",
    "metadata",
    "misc",
    "mnt",
    "odm",
    "odm_dlkm",
    "proc",
    "product",
    "recovery",
    "storage",
    "sys",
    "system",
    "system_dlkm",
    "system_ext",
    "tmp",
    "vendor",
];
const MAKERS_IN: [&str; 4] = ["/mnt/vendor/", "/mnt/product/", "/vendor/", "/odm/"];

/// Whether `mount_point` is a place of the maker's own: its data (`/mnt/vendor/persist`, `/efs`) or its chips'
/// firmware (`/vendor/firmware_mnt`, `/firmware`).
fn makers_own(mount_point: &str) -> bool {
    let Some(rest) = mount_point.strip_prefix('/') else { return false };
    let mut parts = rest.split('/');
    if rest.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return false;
    }
    MAKERS_IN.iter().any(|d| mount_point.len() > d.len() && mount_point.starts_with(d))
        || parts.next().is_some_and(|f| !ANDROIDS.contains(&f) && !f.ends_with("_dlkm"))
}

/// The partitions of the maker's own that its fstab mounts, with a filesystem (not raw `emmc` areas): its data and
/// its chips' firmware. `slot` (`_a`) goes on the names of those the fstab says have two.
pub fn vendor_data(text: &str, slot: &str) -> Vec<Entry> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (dev, mp, fs) = (w.next()?, w.next()?, w.next()?);
            let (flags, manager) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
            let partition = dev.rsplit_once("/by-name/")?.1;
            let name_ok = !partition.is_empty() && !partition.contains('/') && partition != "." && partition != "..";
            // The place ends up in a mount's option text (the writable copy's layers): none of its separators.
            let plain = |s: &str| !s.contains([',', ':', '\\', '=']);
            let two = manager.split(',').any(|f| f == "slotselect");
            let partition = format!("{partition}{}", if two { slot } else { "" });
            (name_ok && makers_own(mp) && plain(mp) && plain(&partition) && fs != "emmc" && fs != "swap").then(|| {
                Entry {
                    partition,
                    mount_point: mp.to_string(),
                    fs_type: fs.to_string(),
                    fixed: flags.split(',').any(|f| f == "ro"),
                    options: options(fs, flags),
                }
            })
        })
        .collect()
}

/// The filesystem's own options for a read-only mount that never writes: whose the files are for FAT (it keeps no
/// owners itself), and no journal replay, in each filesystem's own word.
fn options(fs: &str, flags: &str) -> String {
    const FAT: [&str; 7] = ["uid", "gid", "umask", "dmask", "fmask", "shortname", "utf8"];
    match fs {
        "ext4" | "ext3" => "noload".into(),
        "f2fs" => "norecovery".into(),
        "vfat" => {
            flags.split(',').filter(|f| FAT.contains(&f.split('=').next().unwrap_or(""))).collect::<Vec<_>>().join(",")
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_data_partitions() {
        let t = "# c\n\
            system /system ext4 ro wait,avb\n\
            /dev/block/platform/bootdevice/by-name/userdata /data ext4 noatime wait\n\
            /dev/block/platform/bootdevice/by-name/nvdata /mnt/vendor/nvdata ext4 noatime wait,check\n\
            /dev/block/platform/bootdevice/by-name/persist /mnt/vendor/persist ext4 noatime wait\n\
            /dev/block/platform/bootdevice/by-name/nvram /nvram emmc defaults defaults\n\
            /dev/block/by-name/x /mnt/vendor/raw emmc defaults defaults\n";
        let v = vendor_data(t, "");
        assert_eq!(v.iter().map(|e| e.partition.as_str()).collect::<Vec<_>>(), ["nvdata", "persist"]);
        assert_eq!(v[0].mount_point, "/mnt/vendor/nvdata");
    }

    #[test]
    fn firmware_partitions_and_their_options() {
        let t = "/dev/block/bootdevice/by-name/modem /vendor/firmware_mnt vfat \
            ro,shortname=lower,uid=1000,gid=1000,dmask=227,fmask=337,context=u:object_r:firmware_file:s0 wait,slotselect\n\
            /dev/block/bootdevice/by-name/dsp /vendor/dsp ext4 ro,nosuid,nodev,barrier=1 wait,slotselect\n\
            /dev/block/by-name/efs /efs f2fs noatime,nosuid wait\n\
            /dev/block/by-name/modem /firmware vfat ro wait\n";
        let v = vendor_data(t, "_b");
        let got: Vec<(&str, &str, bool)> =
            v.iter().map(|e| (e.partition.as_str(), e.options.as_str(), e.fixed)).collect();
        assert_eq!(
            got,
            [
                ("modem_b", "shortname=lower,uid=1000,gid=1000,dmask=227,fmask=337", true),
                ("dsp_b", "noload", true),
                ("efs", "norecovery", false),
                ("modem", "", true)
            ]
        );
    }

    #[test]
    fn broken_lines() {
        for l in [
            "/dev/block/by-name/a",
            "/dev/block/by-name/a /mnt/vendor/a",
            "/dev/block/by-name/ /mnt/vendor/a ext4",
            "/dev/block/by-name/.. /mnt/vendor/a ext4",
            "/dev/block/by-name/a /mnt/vendor/ ext4",
            "/dev/block/by-name/a /mnt/vendor/../data ext4",
            "/dev/block/sda1 /mnt/vendor/a ext4",
            "/dev/block/by-name/a /mnt/vendorx ext4",
            "/dev/block/by-name/a /data ext4",
            "/dev/block/by-name/a /system/x ext4",
            "/dev/block/by-name/a /vendor ext4",
            "/dev/block/by-name/a /vendor_dlkm ext4",
            "/dev/block/by-name/a / ext4",
            "/dev/block/by-name/a //data ext4",
            "/dev/block/by-name/a efs ext4",
            "/dev/block/by-name/a /mnt/vendor/a,upperdir=/x ext4",
            "/dev/block/by-name/a /mnt/vendor/a:/data ext4",
            "/dev/block/by-name/a,b /mnt/vendor/a ext4",
        ] {
            assert!(vendor_data(l, "_a").is_empty(), "{l}");
        }
    }
}
