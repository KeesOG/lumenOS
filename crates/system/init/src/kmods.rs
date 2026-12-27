//! Vendor edge (D78): the vendor's kernel modules (AUDIT U3). On phones with Google's generic kernel the drivers
//! for storage, display and touch are modules. The bootloader hands the kernel the vendor's ramdisk with Lumen's
//! right after it, so the vendor's `/lib/modules` (the files and the lists depmod wrote) is in the root beside
//! `/init`; more sit on the `*_dlkm` partitions. What to load and in which order is `modlist`'s (Android's
//! first-stage rules, since the vendor wrote the lists for them); this module reads the files and loads.

use std::collections::HashSet;
use std::fs;

const BASE: &str = "/lib/modules";

/// What loading the modules of one directory came to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub loaded: usize,
    pub already: usize,
    pub failed: Vec<String>,
    pub skipped: Vec<String>,
}

impl Outcome {
    fn line(&self, dir: &str, ms: f64) -> String {
        let first = |what: &str, list: &[String]| match list.first() {
            Some(f) => format!(", {} {what} (first: {f})", list.len()),
            None => String::new(),
        };
        format!(
            "{dir}: {} loaded, {} already there{}{} ({ms:.1} ms)",
            self.loaded,
            self.already,
            first("failed", &self.failed),
            first("skipped", &self.skipped)
        )
    }
}

/// The kernel's page size (AT_PAGESZ of this process); 4096 when it cannot be read.
fn page_size() -> usize {
    const AT_PAGESZ: u64 = 6;
    let auxv = fs::read("/proc/self/auxv").unwrap_or_default();
    auxv.as_chunks::<16>()
        .0
        .iter()
        .find_map(|pair| {
            let (key, value) = pair.split_first_chunk::<8>()?;
            let value = u64::from_ne_bytes(*value.first_chunk::<8>()?);
            (u64::from_ne_bytes(*key) == AT_PAGESZ).then(|| usize::try_from(value).ok()).flatten()
        })
        .unwrap_or(4096)
}

/// The names a load is asked for, and what goes with them.
#[derive(Default)]
struct Asked<'a> {
    /// The names, one a line.
    names: &'a str,
    /// Parameters for them, after those of the maker's list.
    params: &'a str,
    /// The maker's blocklist counts for the names.
    blocklist: bool,
    /// More lines of a blocklist, from elsewhere.
    also_blocked: &'a str,
    cmdline: &'a str,
    /// The modules in the kernel by now: not read again.
    present: HashSet<String>,
}

/// Loads what `dir`'s `modules.load` names, with `load` doing one module (path, parameters; Ok(false) = it was
/// there already). None when the directory has no load list. One module that fails does not stop the rest: the
/// vendor's list also names drivers for hardware a given model lacks.
pub fn load_dir(dir: &str, cmdline: &str, load: impl FnMut(&str, &str) -> std::io::Result<bool>) -> Option<Outcome> {
    let names = fs::read_to_string(format!("{dir}/modules.load")).ok()?;
    Some(load_names(dir, &Asked { names: &names, blocklist: true, cmdline, ..Asked::default() }, load))
}

/// Loads the modules `asked` for from `dir`, each with what it needs, by the lists beside them.
fn load_names(dir: &str, asked: &Asked, mut load: impl FnMut(&str, &str) -> std::io::Result<bool>) -> Outcome {
    let text = |f: &str| fs::read_to_string(format!("{dir}/{f}")).unwrap_or_default();
    let (dep, softdep, options) = (text("modules.dep"), text("modules.softdep"), text("modules.options"));
    let blocklist = if asked.blocklist { text("modules.blocklist") + "\n" + asked.also_blocked } else { String::new() };
    let lists = modlist::Lists {
        load: asked.names,
        dep: &dep,
        softdep: &softdep,
        blocklist: &blocklist,
        options: &options,
        cmdline: asked.cmdline,
    };
    let plan = modlist::plan(dir, &lists);
    let mut out = Outcome { skipped: plan.skipped, ..Outcome::default() };
    let named: HashSet<String> = match asked.params {
        "" => HashSet::new(),
        _ => asked.names.lines().map(modlist::name).collect(),
    };
    for step in &plan.steps {
        let name = modlist::name(&step.path);
        if asked.present.contains(&name) {
            out.already = out.already.saturating_add(1);
            continue;
        }
        let options = if named.contains(&name) {
            format!("{} {}", step.options, asked.params).trim_start().to_string()
        } else {
            step.options.clone()
        };
        match load(&step.path, &options) {
            Ok(true) => out.loaded = out.loaded.saturating_add(1),
            Ok(false) => out.already = out.already.saturating_add(1),
            Err(e) => out.failed.push(format!("{name}: {e}")),
        }
    }
    out
}

/// Where the lists of `dir` are for the running kernel: in a folder named after it (the generic kernel's own
/// partition has them there), else in `dir` itself.
fn place(dir: &str) -> String {
    let dir = dir.trim_end_matches('/');
    let release = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    place_for(dir, release.trim(), page_size())
}

fn place_for(dir: &str, release: &str, page: usize) -> String {
    let folders: Vec<String> = fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
    modlist::first_stage_folders(&folders, release, page)
        .into_iter()
        .map(|f| format!("{dir}/{f}"))
        .find(|d| std::path::Path::new(d).join("modules.dep").exists())
        .unwrap_or_else(|| dir.to_string())
}

/// The generic kernel's own modules, and the maker's list of those it does not want (Qualcomm keeps it beside its
/// own modules, for the script that loads the others).
const GENERIC: &str = "/system_dlkm/";
const GENERIC_BLOCKED: &str = "/vendor_dlkm/lib/modules/system_dlkm.modules.blocklist";

/// Every module of `dir`: those its load list names, or all it has when it has no such list.
fn load_all(dir: &str) -> Option<(String, Outcome)> {
    let at = place(dir);
    let names = match fs::read_to_string(format!("{at}/modules.load")) {
        Ok(names) => names,
        Err(_) => {
            let dep = fs::read_to_string(format!("{at}/modules.dep")).ok()?;
            dep.lines().filter_map(|l| l.split_once(':')).map(|(m, _)| format!("{}\n", m.trim())).collect()
        }
    };
    let generic = fs::canonicalize(&at).is_ok_and(|p| p.starts_with(GENERIC));
    let blocked = if generic { fs::read_to_string(GENERIC_BLOCKED).unwrap_or_default() } else { String::new() };
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let asked = Asked {
        names: &names,
        blocklist: true,
        also_blocked: &blocked,
        cmdline: &cmdline,
        present: present(),
        ..Asked::default()
    };
    let out = load_names(&at, &asked, kernel_load);
    Some((at, out))
}

/// The names of the modules in the kernel.
fn present() -> HashSet<String> {
    let text = fs::read_to_string("/proc/modules").unwrap_or_default();
    text.lines().filter_map(|l| l.split_whitespace().next()).map(String::from).collect()
}

/// All modules of a directory, for a maker's script; a log line, None when the phone has no such directory.
pub fn directory(dir: &str) -> Option<String> {
    let t = lsys::now_ns();
    load_all(dir).map(|(at, out)| out.line(&at, lsys::ms(lsys::now_ns() - t)))
}

/// What a maker's script asks of `modprobe`: Ok(false) when none of it is on this phone (a script names the
/// modules of every model, and those a kernel has built in).
pub fn modprobe(m: &vendorrc::modules::Modprobe) -> Result<bool, String> {
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let mut total = Outcome::default();
    // A list names the directory it is in too.
    let of_list = m.list.as_deref().and_then(|l| l.rsplit_once('/')).map(|(d, _)| d);
    let base = if m.dirs.is_empty() && of_list.is_none() { Some(BASE) } else { None };
    let mut seen = Vec::new();
    for dir in m.dirs.iter().map(String::as_str).chain(of_list).chain(base) {
        let at = place(dir);
        if seen.contains(&at) {
            continue;
        }
        let mut names = m.names.join("\n");
        if let Some(l) = m.list.as_deref().filter(|_| of_list.is_some_and(|d| place(d) == at)) {
            let listed = fs::read_to_string(l).or_else(|_| fs::read_to_string(format!("{at}/modules.load")));
            names = format!("{names}\n{}", listed.unwrap_or_default());
        }
        let asked = Asked {
            names: &names,
            params: &m.params,
            blocklist: m.blocklist,
            cmdline: &cmdline,
            present: present(),
            ..Asked::default()
        };
        let out = load_names(&at, &asked, kernel_load);
        total.loaded = total.loaded.saturating_add(out.loaded);
        total.already = total.already.saturating_add(out.already);
        total.failed.extend(out.failed);
        seen.push(at);
    }
    match total.failed.first() {
        Some(first) => Err(format!("{} not loaded, first {first}", total.failed.len())),
        None => Ok(total.loaded.saturating_add(total.already) > 0),
    }
}

fn kernel_load(path: &str, parameters: &str) -> std::io::Result<bool> {
    lsys::load_module_with(path, parameters, false)
}

/// The modules in the ramdisk, before storage (the storage driver is one of them): the folder of the running
/// kernel, else the directory itself. Returns log lines and how many modules are in the kernel through it.
pub fn first_stage() -> (Vec<String>, usize) {
    let Ok(dir) = fs::read_dir(BASE) else { return (Vec::new(), 0) };
    let folders: Vec<String> = dir
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
    let release = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let mut lines = Vec::new();
    let tried = modlist::first_stage_folders(&folders, release.trim(), page_size());
    for dir in tried.iter().map(|f| format!("{BASE}/{f}")).chain([BASE.to_string()]) {
        let t = lsys::now_ns();
        let Some(out) = load_dir(&dir, &cmdline, kernel_load) else { continue };
        lines.push(out.line(&dir, lsys::ms(lsys::now_ns() - t)));
        let n = out.loaded.saturating_add(out.already);
        if n > 0 {
            return (lines, n);
        }
    }
    (lines, 0)
}

/// The modules on the partitions, after storage: the load lists of `system_dlkm` (the generic kernel's own, which the
/// maker's need: `rfkill` for Wi-Fi), `vendor_dlkm` and `odm_dlkm`, and of `vendor`
/// when it has its own (each directory once: on many phones `/vendor/lib/modules` is a link to `vendor_dlkm`'s).
pub fn partitions() -> Vec<String> {
    let mut seen = Vec::new();
    let mut lines = Vec::new();
    for dir in ["/system_dlkm/lib/modules", "/vendor_dlkm/lib/modules", "/odm_dlkm/lib/modules", "/vendor/lib/modules"]
    {
        let Ok(real) = fs::canonicalize(dir) else { continue };
        if !seen.contains(&real) {
            lines.extend(directory(dir));
            seen.push(real);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directorys_list_is_loaded_in_order_and_a_failure_does_not_stop_it() {
        let dir = std::env::temp_dir().join(format!("lumen-kmods-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let d = dir.to_str().unwrap();
        assert_eq!(load_dir(d, "", |_, _| Ok(true)), None, "no list: nothing to do");
        fs::write(dir.join("modules.load"), "ufs.ko\ntouch.ko\ngone.ko\nold.ko\n").unwrap();
        fs::write(dir.join("modules.dep"), "ufs.ko: phy.ko\nphy.ko:\ntouch.ko:\nold.ko:\n").unwrap();
        fs::write(dir.join("modules.options"), "options ufs fast=1\n").unwrap();
        let mut asked = Vec::new();
        let out = load_dir(d, "console=x touch.rate=120", |path, parameters| {
            asked.push((path.rsplit('/').next().unwrap().to_string(), parameters.to_string()));
            match asked.len() {
                3 => Err(std::io::Error::from_raw_os_error(19)),
                4 => Ok(false),
                _ => Ok(true),
            }
        })
        .unwrap();
        let want = [("phy.ko", ""), ("ufs.ko", "fast=1"), ("touch.ko", "rate=120"), ("old.ko", "")];
        assert_eq!(asked, want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!((out.loaded, out.already, out.failed.len()), (2, 1, 1));
        assert!(out.failed[0].starts_with("touch: "));
        assert_eq!(out.skipped, ["gone: not in modules.dep"]);
        assert!(out.line("/m", 1.0).starts_with("/m: 2 loaded, 1 already there, 1 failed (first: touch: "));
        fs::remove_dir_all(&dir).unwrap();
        assert!(page_size().is_power_of_two());
    }

    #[test]
    fn named_modules_with_parameters_and_the_kernels_folder() {
        let dir = std::env::temp_dir().join(format!("lumen-modprobe-{}", std::process::id()));
        let inner = dir.join("6.6.30-android15-8-g1-4k");
        fs::create_dir_all(&inner).unwrap();
        let d = dir.to_str().unwrap();
        // Without lists in the kernel's folder the directory itself counts.
        assert_eq!(place_for(d, "6.6.30-android15-8-g1-4k", 4096), d);
        fs::write(inner.join("modules.dep"), "net/rfkill.ko:\nwlan.ko: net/rfkill.ko\nbad.ko:\n").unwrap();
        let at = place_for(d, "6.6.30-android15-8-g1-4k", 4096);
        assert_eq!(at, inner.to_str().unwrap());
        assert_eq!(place_for(d, "5.10.1", 4096), d);
        fs::write(inner.join("modules.blocklist"), "blocklist bad\n").unwrap();
        fs::write(inner.join("modules.options"), "options wlan a=1\n").unwrap();
        let run = |asked: Asked| {
            let mut got = Vec::new();
            let out = load_names(&at, &asked, |p, o| {
                got.push(format!("{} {o}", modlist::name(p)));
                Ok(true)
            });
            (got, out)
        };
        let (got, _) = run(Asked { names: "wlan", params: "b=2", ..Asked::default() });
        assert_eq!(got, ["rfkill ", "wlan a=1 b=2"], "the parameters are the named module's");
        let (got, out) = run(Asked { names: "wlan\nbad", present: ["rfkill".to_string()].into(), ..Asked::default() });
        assert_eq!((got, out.already), (vec!["wlan a=1".to_string(), "bad ".into()], 1), "not read again");
        let (got, _) =
            run(Asked { names: "wlan\nbad", blocklist: true, also_blocked: "blocklist wlan", ..Asked::default() });
        assert!(got.is_empty());
        fs::remove_dir_all(&dir).unwrap();
        // A directory the phone does not have is no fault.
        let none = vendorrc::modules::Modprobe {
            dirs: vec!["/nonexistent-lumen".into()],
            names: vec!["wlan".into()],
            ..Default::default()
        };
        assert_eq!(modprobe(&none), Ok(false));
        assert_eq!(directory("/nonexistent-lumen"), None);
    }
}
