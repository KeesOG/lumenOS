//! Vendor edge (D78): speaks Android's interfaces to the vendor's code; Lumen asks it in Lumen's terms.
//!
//! What the phone's essential vendor drivers (the GPU's EGL/GLES blobs) need before they load, written by Lumen
//! itself (D14; no Android tools or services):
//!
//! - `/apex`: the bionic runtime (linker, libc) and the VNDK version the vendor was built against, from the phone's
//!   own system partition, packed or not, found by the name in their manifests ([`Libraries`], D146).
//! - `/linkerconfig/ld.config.txt`: linker namespaces in which Lumen programs are *vendor-class*: their search path
//!   is the vendor's, VNDK libraries come from where the phone keeps them (a vendor built for Android 15 or later has
//!   none and brings all it needs), and only the phone's LLNDK list comes from /system.
//! - Firmware: the kernel's user-helper requests (`SUBSYSTEM=firmware`) answered from the vendor's own
//!   `firmware_directories`, after storage is mounted.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Condvar, Mutex};

const MS_NOSUID: u64 = 2;
const MS_NODEV: u64 = 4;
const MS_NOEXEC: u64 = 8;
const MS_BIND: u64 = 4096;

/// Where flattened APEX directories live in a system tree, in search order.
const APEX_DIRS: [&str; 3] = ["/system/apex", "/system/system_ext/apex", "/system_ext/apex"];

/// Directories Lumen programs that load vendor drivers run from.
#[cfg(feature = "dev")]
pub const PROGRAM_DIRS: [&str; 2] = ["/lumen/bin/", "/tmp/lumen/"];
/// A release build has no world-writable program directory (D42).
#[cfg(not(feature = "dev"))]
pub const PROGRAM_DIRS: [&str; 1] = ["/lumen/bin/"];
/// The linker's permitted paths for Lumen's programs: /tmp/lumen (where the bridge puts pushed programs) only in a
/// dev build.
const LUMEN_PATHS: &str = if cfg!(feature = "dev") { "/lumen:/tmp/lumen" } else { "/lumen" };

/// The vendor's own programs (its HAL services: composer, allocator): the same vendor world, as Android's linker
/// config gives `/vendor/bin` and `/odm/bin` its `[vendor]` section. Without this they match no section and bionic
/// falls back to /system/lib first: the system's libraries instead of the vendor's VNDK ones.
pub const VENDOR_BIN_DIRS: [&str; 2] = ["/vendor/bin/", "/odm/bin/"];

/// A property from Android-style `key=value` files (first file that has it wins).
pub fn prop(files: &[&str], key: &str) -> Option<String> {
    files.iter().find_map(|f| {
        fs::read_to_string(f)
            .ok()?
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('=').map(|v| v.trim().to_string()))
    })
}

/// Where a phone keeps the Android libraries its drivers load beside their own.
#[derive(Debug, Default, PartialEq)]
pub struct Libraries {
    /// The VNDK's folders, `${LIB}` for lib or lib64. None: the vendor has no VNDK, it brings all it needs.
    pub vndk: Vec<String>,
    /// The libraries the system gives vendor code (the phone's list).
    pub llndk: Vec<String>,
    /// The vendor counts on a VNDK the phone keeps nowhere: it takes any library from the system, as Android lets
    /// the vendors of phones that came before the VNDK (`ro.vndk.lite`).
    pub open: bool,
    /// The phone's linker is Android 8's: it cannot be told to let every library through a link, and refuses the
    /// whole configuration for it. Its programs get one namespace with every folder in it.
    pub flat: bool,
}

/// The LLNDK of a phone that has no list of it: what every version of Android has given vendors.
const LLNDK: [&str; 11] = [
    "libEGL.so",
    "libGLESv1_CM.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "libc.so",
    "libdl.so",
    "liblog.so",
    "libm.so",
    "libnativewindow.so",
    "libsync.so",
    "libvndksupport.so",
];

impl Libraries {
    /// Read from the phone's files under `root` (`/`), the APEXes active. `vndk`: the version the vendor declares.
    pub fn find(root: &Path, vndk: Option<&str>) -> Libraries {
        let has = |p: &str| root.join(p.trim_start_matches('/')).is_dir();
        // Its APEX (Android 11+); before that, folders in /system, on the oldest without a version.
        let apex = vndk.map(|v| format!("/apex/com.android.vndk.v{v}")).filter(|p| has(p));
        let dirs = match (&apex, vndk) {
            (Some(a), _) => vec![format!("{a}/${{LIB}}")],
            (None, Some(v)) => ["vndk-sp", "vndk"]
                .iter()
                .filter_map(|d| {
                    [format!("{d}-{v}"), d.to_string()].into_iter().find(|d| has(&format!("/system/lib64/{d}")))
                })
                .map(|d| format!("/system/${{LIB}}/{d}"))
                .collect(),
            (None, None) => vec![],
        };
        let lists = [
            apex.zip(vndk).map(|(a, v)| format!("{a}/etc/llndk.libraries.{v}.txt")),
            vndk.map(|v| format!("/system/etc/llndk.libraries.{v}.txt")),
            Some("/system/etc/llndk.libraries.txt".to_string()),
        ];
        // (Names only: what is no plain library name does not get into the configuration.)
        let name =
            |l: &str| l.ends_with(".so") && l.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+@".contains(&b));
        let llndk = lists
            .into_iter()
            .flatten()
            .filter_map(|f| fs::read_to_string(root.join(f.trim_start_matches('/'))).ok())
            .map(|t| t.lines().map(str::trim).filter(|l| name(l)).map(String::from).collect::<Vec<_>>())
            .find(|l| !l.is_empty())
            .unwrap_or_else(|| LLNDK.map(String::from).to_vec());
        // (Android 9, the first whose linker reads `allow_all_shared_libs`, is SDK 28.)
        let build = root.join("system/build.prop");
        let sdk = prop(&[&build.to_string_lossy()], "ro.build.version.sdk").and_then(|v| v.parse::<u32>().ok());
        Libraries { open: vndk.is_some() && dirs.is_empty(), vndk: dirs, llndk, flat: sdk.is_some_and(|s| s < 28) }
    }
}

/// The linker configuration for the libraries `libs`; `apexes` = the active vendor APEXes: each gets its own section, in which its programs (`/apex/<name>/bin/`)
/// find its own libraries first and then the same vendor world (as Android gives each APEX its own namespace).
pub fn ld_config(libs: &Libraries, apexes: &[String]) -> String {
    let mut dirs: String = PROGRAM_DIRS.iter().chain(&VENDOR_BIN_DIRS).map(|d| format!("dir.lumen = {d}\n")).collect();
    for (i, n) in apexes.iter().enumerate() {
        dirs += &format!("dir.apex{i} = /apex/{n}/bin/\n");
    }
    let mut out = format!("# Lumen linker namespaces, written by lumen-init (vendor-class programs).\n{dirs}");
    out += &section("lumen", None, libs);
    for (i, n) in apexes.iter().enumerate() {
        out += &section(&format!("apex{i}"), Some(n), libs);
    }
    out
}

/// Where Android's linker looks for a vendor's libraries (its linkerconfig, `vendordefault.cc`).
const VENDOR_LIBS: [&str; 4] = ["/odm/${LIB}", "/vendor/${LIB}", "/vendor/${LIB}/hw", "/vendor/${LIB}/egl"];
/// What a maker adds to the VNDK, before the VNDK itself (`vndk.cc`).
const VENDOR_VNDK: [&str; 4] =
    ["/odm/${LIB}/vndk-sp", "/odm/${LIB}/vndk", "/vendor/${LIB}/vndk-sp", "/vendor/${LIB}/vndk"];

/// One section: `default` (the program) and `sphal` (where libvndksupport loads HAL modules such as gralloc) see
/// the vendor world (an APEX's own libraries first): vendor paths, VNDK through `vndk` where there is one, LLNDK
/// from `system`.
fn section(name: &str, apex: Option<&str>, libs: &Libraries) -> String {
    let system = |ns: &str| match libs.open {
        true => format!("namespace.{ns}.link.system.allow_all_shared_libs = true\n"),
        false => format!("namespace.{ns}.link.system.shared_libs = {}\n", libs.llndk.join(":")),
    };
    if libs.flat {
        let mut dirs = VENDOR_LIBS.map(String::from).to_vec();
        dirs.extend(libs.vndk.iter().cloned().chain(["/system/${LIB}".to_string()]));
        let ns = |n: &str| {
            format!(
                "namespace.{n}.isolated = false\nnamespace.{n}.visible = true\nnamespace.{n}.search.paths = {own}{}\n",
                dirs.join(":"),
                own = apex.map(|a| format!("/apex/{a}/${{LIB}}:")).unwrap_or_default(),
            )
        };
        return format!("\n[{name}]\nadditional.namespaces = sphal\n{}{}", ns("default"), ns("sphal"));
    }
    let none = libs.vndk.is_empty();
    let links = if none { "system" } else { "vndk,system" };
    let (own, own_dir) = match apex {
        Some(a) => (format!("/apex/{a}/${{LIB}}:"), format!(":/apex/{a}")),
        None => (String::new(), String::new()),
    };
    let vendor_ns = |ns: &str| {
        let vndk =
            if none { String::new() } else { format!("namespace.{ns}.link.vndk.allow_all_shared_libs = true\n") };
        format!(
            "namespace.{ns}.isolated = true\n\
             namespace.{ns}.search.paths = {own}{vendor}\n\
             namespace.{ns}.permitted.paths = /odm:/vendor:/system/vendor:{LUMEN_PATHS}{own_dir}\n\
             namespace.{ns}.links = {links}\n\
             {vndk}{system}",
            vendor = VENDOR_LIBS.join(":"),
            system = system(ns),
        )
    };
    let vndk = if none {
        String::new()
    } else {
        format!(
            "namespace.vndk.isolated = true\n\
             namespace.vndk.visible = true\n\
             namespace.vndk.search.paths = {}\n\
             namespace.vndk.permitted.paths = /odm/${{LIB}}/hw:/odm/${{LIB}}/egl:/vendor/${{LIB}}/hw:/vendor/${{LIB}}/egl\n\
             namespace.vndk.links = sphal,system\n\
             namespace.vndk.link.sphal.allow_all_shared_libs = true\n\
             {}",
            VENDOR_VNDK.map(String::from).iter().chain(&libs.vndk).cloned().collect::<Vec<_>>().join(":"),
            system("vndk"),
        )
    };
    format!(
        "\n\
         [{name}]\n\
         additional.namespaces = sphal,{links}\n\
         {default}\
         namespace.sphal.visible = true\n\
         {sphal}\
         {vndk}\
         namespace.system.isolated = false\n\
         namespace.system.search.paths = /system/${{LIB}}:/apex/com.android.runtime/${{LIB}}/bionic\n",
        default = vendor_ns("default"),
        sphal = vendor_ns("sphal"),
    )
}

/// Property files in load order (the first value of a name wins, as for Android's ro.*): the vendor's world first.
const PROP_FILES: [&str; 12] = [
    "/vendor/default.prop",
    "/vendor/build.prop",
    "/odm/etc/build.prop",
    "/vendor/odm/etc/build.prop",
    "/system/build.prop",
    "/system/etc/prop.default",
    "/product/build.prop",
    // Where phones since Android 11 keep them.
    "/odm/build.prop",
    "/vendor_dlkm/etc/build.prop",
    "/system_ext/etc/build.prop",
    "/system_ext/build.prop",
    "/product/etc/build.prop",
];

/// Writes /dev/__properties__ from the boot parameters and the partitions' property files; returns the count.
fn write_properties() -> io::Result<usize> {
    let mut area = props::Area::new();
    let mut n = 0;
    for (k, v) in props::boot_props(&props::boot::handover()) {
        n += usize::from(area.add(&k, &v));
    }
    for f in PROP_FILES {
        for (k, v) in props::parse_prop_file(&fs::read_to_string(f).unwrap_or_default()) {
            n += usize::from(area.add(&k, &v));
        }
    }
    // bionic speaks the request format of init's property service (SETPROP2) when the area says so.
    n += usize::from(area.add("ro.property_service.version", "2"));
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let tmp = "/dev/__properties__.new";
    let whole = area.bytes();
    let mut f = fs::File::create(tmp)?;
    f.write_all(whole.get(..area.filled()).unwrap_or(&whole))?;
    f.set_len(whole.len() as u64)?;
    fs::set_permissions(tmp, fs::Permissions::from_mode(0o444))?;
    fs::rename(tmp, "/dev/__properties__")?;
    Ok(n)
}

/// Makes the control groups the vendor's scripts, HALs and drivers expect ([`vendorrc::cgroups`], D113): each
/// hierarchy mounted, its groups made (a `cpuset` group gets every processor and memory node, as Android's init
/// copies them), all of it given to Android's `system` user where the phone knows one. Returns the line to log.
pub fn control_groups(scripts: &vendorrc::Scripts, names: &vendorrc::Names) -> String {
    use std::os::unix::fs::PermissionsExt;
    let plan = vendorrc::cgroups::plan(&fs::read_to_string("/proc/cgroups").unwrap_or_default(), scripts);
    let system = names.id("system");
    let (mut made, mut failed) = (vec![], vec![]);
    for h in &plan {
        let mounted = fs::create_dir_all(h.path).and_then(|()| {
            lsys::mount_fs(
                "none",
                h.path,
                h.fstype,
                MS_NOSUID | MS_NODEV | MS_NOEXEC,
                if h.fstype == "cgroup" { h.controller } else { "" },
            )
        });
        if let Err(e) = mounted {
            failed.push(format!("{}: {e}", h.path));
            continue;
        }
        let give = |dir: &Path| {
            for f in [dir.to_path_buf(), dir.join("tasks"), dir.join("cgroup.procs")] {
                if let Some(id) = system {
                    let _ = std::os::unix::fs::chown(&f, Some(id), Some(id));
                }
                if f != dir {
                    let _ = fs::set_permissions(&f, fs::Permissions::from_mode(0o664));
                }
            }
        };
        give(Path::new(h.path));
        let mut groups = 0usize;
        for g in &h.groups {
            let dir = Path::new(h.path).join(g);
            if let Err(e) = fs::create_dir(&dir) {
                failed.push(format!("{}: {e}", dir.display()));
                continue;
            }
            // A new cpuset group runs nothing until it has processors and memory: its parent's.
            for f in ["cpus", "mems"].iter().filter(|_| h.controller == "cpuset") {
                let parent = dir.parent().map_or_else(|| Path::new(h.path).to_path_buf(), Path::to_path_buf);
                if let Ok(v) = fs::read_to_string(parent.join(f)) {
                    let _ = fs::write(dir.join(f), v.trim());
                }
            }
            give(&dir);
            groups += 1;
        }
        made.push(format!("{} at {} ({groups} groups)", h.controller, h.path));
    }
    let failed = if failed.is_empty() { String::new() } else { format!("; failed: {}", failed.join("; ")) };
    if made.is_empty() && failed.is_empty() {
        return "control groups: none to make (the kernel offers no controller that is free)".into();
    }
    format!("control groups: {}{failed}", made.join(", "))
}

/// Writes the property area, binds the APEXes, writes the linker configuration; one summary line.
pub fn setup() -> io::Result<String> {
    let nprops = write_properties()?;
    let props = ["/vendor/build.prop", "/vendor/default.prop"];
    let vndk =
        prop(&props, "ro.vndk.version").filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric()));
    fs::create_dir_all("/apex")?;
    lsys::mount_fs("tmpfs", "/apex", "tmpfs", MS_NOSUID | MS_NODEV | MS_NOEXEC, "mode=0755")?;
    // The phone's own: the runtime (none before Android 10: linker and libc lie in /system) and the vendor's VNDK,
    // which a system of the same version calls the current one.
    let mut names = vec!["com.android.runtime".to_string()];
    let mut files = names.clone();
    if let Some(v) = &vndk {
        names.push(format!("com.android.vndk.v{v}"));
        files.extend([format!("com.android.vndk.v{v}"), "com.android.vndk.current".to_string()]);
    }
    let own = apex::activate_only(&APEX_DIRS, Path::new("/apex"), &files, &names);
    for w in &own.skipped {
        crate::log(&format!("apex: {w}"));
    }
    // The vendor's own APEXes (HALs shipped as APEXes on newer vendors).
    let report = apex::activate(&apex::VENDOR_DIRS, Path::new("/apex"));
    for w in &report.skipped {
        crate::log(&format!("apex: {w}"));
    }
    fs::write(apex::RECORD, report.record())?;
    let vendor_apexes: Vec<String> = report.active.iter().map(|a| a.name.clone()).collect();
    let libs = Libraries::find(Path::new("/"), vndk.as_deref());
    if !Path::new("/system/bin/linker64").exists() {
        crate::log("vendor drivers: no linker on this phone's system partition: none of them can start");
    }
    fs::create_dir_all("/linkerconfig")?;
    lsys::mount_fs("tmpfs", "/linkerconfig", "tmpfs", MS_NOSUID | MS_NODEV | MS_NOEXEC, "mode=0755")?;
    fs::write("/linkerconfig/ld.config.txt", ld_config(&libs, &vendor_apexes))?;
    // The linkers of Android 8 to 10 read theirs from /system/etc, under a name with the version: the same there.
    for e in fs::read_dir("/system/etc").into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("ld.config.") && name.ends_with(".txt") && e.file_type().is_ok_and(|t| t.is_file()) {
            let at = format!("/system/etc/{name}");
            if let Err(e) = lsys::mount_fs("/linkerconfig/ld.config.txt", &at, "", MS_BIND, "") {
                crate::log(&format!("{at}: {e}; an old linker would read the phone's own"));
            }
        }
    }
    for d in PROGRAM_DIRS {
        let _ = fs::create_dir_all(d);
    }
    let vendor: Vec<String> = report.active.iter().map(|a| format!("{} v{}", a.name, a.version)).collect();
    let own: Vec<String> = own.active.iter().map(|a| format!("{} ({})", a.name, a.source.display())).collect();
    let from = match (&vndk, libs.open) {
        (None, _) => "no VNDK (the vendor brings its libraries)".to_string(),
        (Some(v), true) => format!("VNDK v{v} declared and not on the phone: any system library"),
        (Some(v), false) => format!("VNDK v{v} in {}", libs.vndk.join(" ")),
    };
    Ok(format!(
        "{nprops} properties, {from}, {} LLNDK libraries, APEXes {}; vendor APEXes: {}",
        libs.llndk.len(),
        if own.is_empty() { "none".to_string() } else { own.join(", ") },
        if vendor.is_empty() { "none".to_string() } else { vendor.join(", ") }
    ))
}

// ---- firmware ----

static STORAGE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Called once storage mounting has finished (successful or not): firmware requests stop waiting.
pub fn storage_ready() {
    *STORAGE.0.lock().unwrap_or_else(|p| p.into_inner()) = true;
    STORAGE.1.notify_all();
}

/// Where firmware is looked for: the platform's own folders, then those the vendor's ueventd.rc files name with
/// `firmware_directories` (most name only what comes on top: 262 phones of the corpus leave /vendor/firmware out).
pub fn firmware_dirs(rc: &str) -> Vec<String> {
    let platform = ["/etc/firmware/", "/odm/firmware/", "/vendor/firmware/", "/firmware/image/"];
    let mut dirs: Vec<String> = platform.map(String::from).to_vec();
    for l in rc.lines() {
        let mut words = l.split_whitespace();
        if words.next() == Some("firmware_directories") {
            for d in words {
                if !dirs.iter().any(|x| x == d) {
                    dirs.push(d.into());
                }
            }
        }
    }
    dirs
}

/// The folders firmware is served from on this phone, as its vendor's ueventd files name them.
pub fn firmware_folders() -> Vec<String> {
    let files = vendorrc::ueventd::FILES.iter().chain(&["/ueventd.rc"]);
    let rc: Vec<String> = files.filter_map(|f| fs::read_to_string(f).ok()).collect();
    firmware_dirs(&rc.join("\n"))
}

/// A firmware file by `name` in the first of `dirs` that has it: opened without waiting and only when it is
/// a plain file. Links are followed (makers link calibration files into their data partitions), so what a
/// link leads to may be a pipe or a device a maker's program put there: that is refused, not read.
fn firmware_file(dirs: &[String], name: &str) -> Option<(String, fs::File)> {
    use std::os::unix::fs::OpenOptionsExt;
    const O_NONBLOCK: i32 = 0o4000;
    if name.is_empty() || name.starts_with('/') || name.split('/').any(|c| c == "..") {
        return None;
    }
    dirs.iter().find_map(|d| {
        let f = fs::OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open(Path::new(d).join(name)).ok()?;
        f.metadata().ok()?.is_file().then(|| (format!("{d}{name}"), f))
    })
}

/// Hands `file` to the kernel's loader at `sys` (the request's sysfs directory): piece by piece, so init never
/// holds a whole firmware image in memory, whatever its size. The bytes handed over.
fn hand_firmware(file: &mut fs::File, sys: &Path) -> io::Result<u64> {
    fs::write(sys.join("loading"), "1")?;
    let sent = fs::OpenOptions::new().write(true).open(sys.join("data")).and_then(|mut to| io::copy(file, &mut to));
    // A read or write that failed half-way: the request is ended, never left with half a file marked whole.
    fs::write(sys.join("loading"), if sent.is_ok() { "0" } else { "-1" })?;
    sent
}

/// Answers one user-helper request: `devpath` = DEVPATH of the uevent, `name` = FIRMWARE. Runs on its own thread.
pub fn serve_firmware(name: &str, devpath: &str) -> String {
    let (lock, cv) = &STORAGE;
    drop(cv.wait_while(lock.lock().unwrap_or_else(|p| p.into_inner()), |ready| !*ready));
    let sys = format!("/sys{devpath}");
    let r = match firmware_file(&firmware_folders(), name) {
        Some((path, mut file)) => {
            hand_firmware(&mut file, Path::new(&sys)).map(|n| format!("firmware {name}: {path} ({n} bytes)"))
        }
        // Abort now: the driver tries its next name.
        None => {
            fs::write(format!("{sys}/loading"), "-1").map(|()| format!("firmware {name}: not found, request aborted"))
        }
    };
    r.unwrap_or_else(|e| format!("firmware {name}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_files_and_the_hand_over() {
        let dir = std::env::temp_dir().join(format!("lumen-fw-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (fw, sys, other) = (dir.join("fw"), dir.join("sys"), dir.join("other"));
        for d in [&fw, &sys, &other] {
            fs::create_dir_all(d).unwrap();
        }
        let image: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(fw.join("a.bin"), &image).unwrap();
        fs::write(other.join("real.bin"), b"cal").unwrap();
        std::os::unix::fs::symlink(other.join("real.bin"), fw.join("link.bin")).unwrap();
        lsys::make_node(&other.join("pipe").to_string_lossy(), lsys::S_IFIFO, 0o600, 0, 0).unwrap();
        std::os::unix::fs::symlink(other.join("pipe"), fw.join("pipe.bin")).unwrap();
        fs::create_dir_all(fw.join("folder.bin")).unwrap();
        let dirs = [format!("{}/", fw.display())];
        // A link to a plain file is followed; a pipe behind a link, a folder and names that leave are not taken.
        assert!(firmware_file(&dirs, "link.bin").is_some());
        for bad in ["pipe.bin", "folder.bin", "missing.bin", "../other/real.bin", "/etc/passwd", "", "x/../a.bin"] {
            assert!(firmware_file(&dirs, bad).is_none(), "{bad:?}");
        }
        let (path, mut file) = firmware_file(&dirs, "a.bin").unwrap();
        assert!(path.ends_with("/fw/a.bin"));
        fs::write(sys.join("data"), b"").unwrap();
        assert_eq!(hand_firmware(&mut file, &sys).unwrap(), image.len() as u64);
        assert_eq!(fs::read(sys.join("data")).unwrap(), image);
        assert_eq!(fs::read_to_string(sys.join("loading")).unwrap(), "0");
        // No data file (the request is gone): ended, not marked whole.
        fs::remove_file(sys.join("data")).unwrap();
        let (_, mut file) = firmware_file(&dirs, "a.bin").unwrap();
        assert!(hand_firmware(&mut file, &sys).is_err());
        assert_eq!(fs::read_to_string(sys.join("loading")).unwrap(), "-1");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn firmware_dirs_from_rc() {
        let rc = "# x\nfirmware_directories /vendor/firmware/ /vendor/firmware_mnt/image/\n/dev/null 0666 root root\n\
                  firmware_directories_x /no/\n";
        assert_eq!(firmware_dirs(rc).len(), 5);
        assert_eq!(firmware_dirs(rc).last().map(String::as_str), Some("/vendor/firmware_mnt/image/"));
        assert_eq!(firmware_dirs("").len(), 4);
    }

    fn libs(vndk: &[&str], llndk: &[&str]) -> Libraries {
        let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Libraries { vndk: own(vndk), llndk: own(llndk), open: false, flat: false }
    }

    /// Every way phones have kept these libraries since Android 8.
    #[test]
    fn the_libraries_are_found_where_the_phone_keeps_them() {
        let top = std::env::temp_dir().join(format!("lumen-libs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let phone = |name: &str, dirs: &[&str], files: &[(&str, &str)]| {
            let root = top.join(name);
            for d in dirs {
                fs::create_dir_all(root.join(d)).unwrap();
            }
            for (f, text) in files {
                fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
                fs::write(root.join(f), text).unwrap();
            }
            root
        };
        // Android 11 to 14: the APEX, its own list before the system's.
        let p = phone(
            "apex",
            &["apex/com.android.vndk.v30/lib64", "system/lib64/vndk-30"],
            &[
                ("apex/com.android.vndk.v30/etc/llndk.libraries.30.txt", "libc.so\nlibm.so\n"),
                ("system/etc/llndk.libraries.txt", "libx.so\n"),
            ],
        );
        let l = Libraries::find(&p, Some("30"));
        assert_eq!(l, libs(&["/apex/com.android.vndk.v30/${LIB}"], &["libc.so", "libm.so"]));
        // Android 10: folders with a version. A line that is no library name is left out.
        let list = [("system/etc/llndk.libraries.29.txt", " libc.so \n\nliba.so:libb.so\nx = y\n")];
        let p = phone("folders", &["system/lib64/vndk-29", "system/lib64/vndk-sp-29"], &list);
        let l = Libraries::find(&p, Some("29"));
        assert_eq!(l, libs(&["/system/${LIB}/vndk-sp-29", "/system/${LIB}/vndk-29"], &["libc.so"]));
        // Android 15 and later: no VNDK, only the list.
        let p = phone("none", &[], &[("system/etc/llndk.libraries.txt", "libc.so\nlibbinder_ndk.so\n")]);
        let l = Libraries::find(&p, None);
        assert_eq!(l, libs(&[], &["libc.so", "libbinder_ndk.so"]));
        let c = ld_config(&l, &["com.vendor.gfx".into()]);
        assert!(!c.contains("vndk") && c.contains("additional.namespaces = sphal,system\n"), "{c}");
        assert!(c.contains("namespace.default.links = system\n") && c.contains("namespace.sphal.links = system\n"));
        assert!(c.contains("namespace.sphal.link.system.shared_libs = libc.so:libbinder_ndk.so\n"));
        // A phone from before the VNDK that declares one: any system library, and a list of our own.
        let l = Libraries::find(&phone("lite", &[], &[]), Some("28"));
        assert!(l.open && l.vndk.is_empty() && l.llndk.contains(&"libc.so".to_string()));
        assert!(ld_config(&l, &[]).contains("namespace.default.link.system.allow_all_shared_libs = true\n"));
        // Android 8: folders without a version, and nothing in the configuration its linker does not know.
        let p = phone("eight", &["system/lib64/vndk-sp"], &[("system/build.prop", "ro.build.version.sdk=27\n")]);
        let l = Libraries::find(&p, Some("27"));
        assert_eq!((l.flat, &l.vndk[..]), (true, &["/system/${LIB}/vndk-sp".to_string()][..]));
        let c = ld_config(&l, &[]);
        assert!(!c.contains("allow_all_shared_libs") && !c.contains(".links") && !c.contains("shared_libs"), "{c}");
        assert!(c.contains("/vendor/${LIB}/egl:/system/${LIB}/vndk-sp:/system/${LIB}\n"), "{c}");
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn ld_config_shape() {
        let c = ld_config(&libs(&["/apex/com.android.vndk.v29/${LIB}"], &["libc.so", "liblog.so"]), &[]);
        assert_eq!(c.contains("dir.lumen = /tmp/lumen/\n"), cfg!(feature = "dev"));
        assert_eq!(c.contains("/tmp/lumen"), cfg!(feature = "dev"));
        assert!(!c.contains("dir.apex"));
        assert!(c.contains("dir.lumen = /vendor/bin/\n") && c.contains("dir.lumen = /odm/bin/\n"));
        assert!(c.contains("/vendor/${LIB}/vndk:/apex/com.android.vndk.v29/${LIB}\n"));
        assert!(c.contains("namespace.default.link.system.shared_libs = libc.so:liblog.so\n"));
    }

    #[test]
    fn vendor_apexes_get_sections() {
        let c = ld_config(&libs(&["/apex/com.android.vndk.v33/${LIB}"], &["libc.so"]), &["com.vendor.gfx".into()]);
        assert!(c.contains("dir.apex0 = /apex/com.vendor.gfx/bin/\n"));
        let (lumen, apex) = c.split_once("[apex0]\n").unwrap();
        assert!(lumen.contains("[lumen]\n") && !lumen.contains("/apex/com.vendor.gfx/${LIB}"));
        assert!(
            apex.contains("namespace.default.search.paths = /apex/com.vendor.gfx/${LIB}:/odm/${LIB}:/vendor/${LIB}:")
        );
        assert!(apex.contains(&format!(
            "namespace.sphal.permitted.paths = /odm:/vendor:/system/vendor:{LUMEN_PATHS}:/apex/com.vendor.gfx\n"
        )));
        assert!(apex.contains("/vendor/${LIB}/vndk:/apex/com.android.vndk.v33/${LIB}\n"));
    }

    #[test]
    fn props() {
        let dir = std::env::temp_dir().join(format!("lumen-prop-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("default.prop");
        fs::write(&f, "ro.vndk.versionx=1\nro.vndk.version=29\n").unwrap();
        assert_eq!(prop(&["/nonexistent", f.to_str().unwrap()], "ro.vndk.version").as_deref(), Some("29"));
        fs::remove_dir_all(dir).unwrap();
    }
}
