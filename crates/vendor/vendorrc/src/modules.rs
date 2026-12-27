//! What a maker's script line loads into the kernel through a program of Android's (AUDIT V5): `modprobe`, run by
//! `exec`, and the makers' own loader scripts, run as a service. Lumen runs neither (D63): the line is replaced by
//! the lines that say what the program would do, and init does those itself.
//!
//! The loader scripts come in two shapes, read here from the script and not from its name:
//! - one that reads a list of actions from a file (`modprobe|touch.ko`, `insmod <path>`, `setprop|<name>`, …): its
//!   argument, else the first `….cfg` its text names;
//! - one that loads all modules of a directory, named in its text.
//!
//! Sources: AOSP `toolbox/modprobe.cpp`; Google's `insmod.sh` (Pixel 3 and 6, in the corpus); LineageOS
//! `android_device_motorola_mt6768-common`, `_samsung_sm7325-common`, `_xiaomi_sm8550-common`.
//! All of it is foreign text: what is not understood is left out and said, never a panic.
use crate::action::Step;
use crate::script::Scripts;

/// The words of one script line.
pub type Line = Vec<String>;

/// What stands in for a line that runs a loader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loader {
    pub lines: Vec<Line>,
    /// The script goes on without waiting for it (`exec_background`).
    pub background: bool,
}

/// What `modprobe` was asked to load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modprobe {
    pub dirs: Vec<String>,
    /// The file with the names (`--all=`).
    pub list: Option<String>,
    pub names: Vec<String>,
    /// Parameters for the one name asked for.
    pub params: String,
    /// The blocklist counts for the names too.
    pub blocklist: bool,
}

/// The directories makers keep modules in, the generic kernel's own first (the maker's need them).
const DIRS: [&str; 5] = [
    "/system_dlkm/lib/modules",
    "/system/lib/modules",
    "/vendor_dlkm/lib/modules",
    "/vendor/lib/modules",
    "/odm_dlkm/lib/modules",
];
/// The largest loader script or list of actions read.
pub const TEXT_MOST: u64 = 256 << 10;
/// The most lines taken from one list of actions.
const LINES_MOST: usize = 1024;

fn line(words: &[&str]) -> Line {
    words.iter().map(|w| w.to_string()).collect()
}

/// `modprobe`'s arguments (after its name) as a step.
pub fn modprobe(args: &[&str]) -> Result<Step, String> {
    let mut m = Modprobe::default();
    let mut words = args.iter().copied();
    while let Some(w) = words.next() {
        if let Some(long) = w.strip_prefix("--") {
            match long.split_once('=').unwrap_or((long, "")) {
                ("all", file) => m.list = (!file.is_empty()).then(|| file.to_string()).or(m.list),
                ("use-blocklist", _) => m.blocklist = true,
                ("dirname", "") => m.dirs.extend(words.next().map(String::from)),
                ("dirname", d) => m.dirs.push(d.to_string()),
                ("quiet" | "syslog" | "verbose", _) => {}
                (other, _) => return Ok(Step::NotOurs(format!("modprobe --{other}"))),
            }
        } else if let Some(short) = w.strip_prefix('-') {
            for (at, c) in short.char_indices() {
                // What follows the letter in the same word: the value of a flag that takes one.
                let rest = at.checked_add(1).and_then(|n| short.get(n..)).unwrap_or_default();
                match c {
                    'a' if rest.starts_with('/') => {
                        m.list = Some(rest.to_string());
                        break;
                    }
                    'b' => m.blocklist = true,
                    'd' => {
                        let dir = if rest.is_empty() { words.next().map(String::from) } else { Some(rest.to_string()) };
                        m.dirs.extend(dir);
                        break;
                    }
                    'a' | 'q' | 's' | 'v' => {}
                    other => return Ok(Step::NotOurs(format!("modprobe -{other}"))),
                }
            }
        } else if w.contains('=') {
            if !m.params.is_empty() {
                m.params.push(' ');
            }
            m.params.push_str(w);
        } else {
            m.names.push(w.to_string());
        }
    }
    if m.names.is_empty() && m.list.is_none() {
        return Err("modprobe: no module named".into());
    }
    if !m.params.is_empty() && (m.names.len() > 1 || m.list.is_some()) {
        return Err("modprobe: parameters for more than one module".into());
    }
    Ok(Step::Modprobe(m))
}

/// The program a line runs and whether the script waits for it; None for a line that runs none.
fn program<'a>(l: &'a [String], scripts: &'a Scripts) -> Option<(&'a [String], bool)> {
    let (verb, rest) = l.split_first()?;
    match verb.as_str() {
        // exec [<seclabel> [<user> [<group>…]]] -- <program> <argument>…
        "exec" | "exec_background" => {
            let after = rest.iter().position(|w| w == "--").and_then(|i| rest.get(i.checked_add(1)?..));
            Some((after.unwrap_or(rest), verb == "exec_background"))
        }
        "start" | "exec_start" => Some((&scripts.service(rest.first()?)?.argv, false)),
        _ => None,
    }
}

/// The lines that stand in for `l`, when it runs a loader. `expand` replaces `${…}`, `is_script`
/// says whether a program is a script (asked first: most lines start a driver of megabytes), `read` gives a file's text.
pub fn loader(
    l: &[String],
    scripts: &Scripts,
    expand: &dyn Fn(&str) -> Option<String>,
    is_script: &dyn Fn(&str) -> bool,
    read: &dyn Fn(&str) -> Option<String>,
) -> Option<Loader> {
    let (argv, background) = program(l, scripts)?;
    let argv: Vec<String> = argv.iter().map(|w| expand(w)).collect::<Option<_>>()?;
    let (path, args) = argv.split_first()?;
    let made = |lines| Some(Loader { lines, background });
    if path.rsplit('/').next() == Some("modprobe") {
        return made(vec![std::iter::once("modprobe".to_string()).chain(args.iter().cloned()).collect()]);
    }
    if !is_script(path) {
        return None;
    }
    let script = read(path).filter(|t| t.starts_with("#!") && (t.contains("insmod") || t.contains("modprobe")))?;
    let named = || {
        let mut words = script.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '=' | ';'));
        words.find(|w| w.starts_with('/') && w.ends_with(".cfg")).map(String::from)
    };
    let file = args.iter().find(|a| a.starts_with('/')).cloned().or_else(named);
    if let Some(mut lines) = file.and_then(|f| read(&f)).and_then(|t| actions(&t, expand)) {
        // What the script reports whatever the list says (not inside a loop or a condition).
        lines.extend(reports(&script, false));
        return made(lines);
    }
    // A partition's name for an argument: all of its modules (Samsung).
    if let Some(part) =
        args.iter().find(|a| DIRS.iter().any(|d| d.strip_prefix('/') == Some(&format!("{a}/lib/modules"))))
    {
        return made(vec![line(&["modules", &format!("/{part}/lib/modules")])]);
    }
    if !script.contains("modprobe") || !args.is_empty() {
        return None;
    }
    let mut lines: Vec<Line> = DIRS.iter().filter(|d| names_dir(&script, d)).map(|d| line(&["modules", d])).collect();
    if lines.is_empty() {
        return None;
    }
    lines.extend(reports(&script, true));
    made(lines)
}

/// Whether `text` names the directory `d` itself, not a longer path that ends in it.
fn names_dir(text: &str, d: &str) -> bool {
    text.lines().filter(|l| !l.trim_start().starts_with('#')).any(|l| {
        l.match_indices(d).any(|(at, _)| {
            !l.get(..at)
                .and_then(|b| b.chars().next_back())
                .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '/')
        })
    })
}

/// The properties a loader script sets to a plain value: every one, or only those outside its blocks.
fn reports(script: &str, all: bool) -> impl Iterator<Item = Line> + '_ {
    script.lines().filter(move |l| all || !l.starts_with(char::is_whitespace)).filter_map(|l| {
        let mut w = l.split_whitespace();
        let (Some("setprop"), Some(name), Some(value), None) = (w.next(), w.next(), w.next(), w.next()) else {
            return None;
        };
        (!name.contains(['$', '"']) && !value.contains(['$', '"'])).then(|| line(&["setprop", name, value]))
    })
}

/// A list of actions as script lines; None when the text is something else.
fn actions(text: &str, expand: &dyn Fn(&str) -> Option<String>) -> Option<Vec<Line>> {
    let mut out: Vec<Line> = vec![];
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).take(LINES_MOST) {
        let (verb, arg) = l.split_once(['|', ' ']).unwrap_or((l, ""));
        let arg = arg.trim();
        let words: Vec<&str> = arg.split_whitespace().collect();
        match verb {
            "insmod" => out.push([&["insmod"], &words[..]].concat().iter().map(|w| w.to_string()).collect()),
            "setprop" => out.push(line(&["setprop", arg, "1"])),
            "enable" => out.push(line(&["write", arg, "1"])),
            "modprobe" => out.extend(asked(&words)),
            "condinsmod" => {
                let mut parts = arg.split('|');
                let (Some(p), Some(yes), Some(no)) = (parts.next(), parts.next(), parts.next()) else { continue };
                let on = expand(&format!("${{{p}:-}}")).is_some_and(|v| v == "true");
                out.extend(asked(&[if on { yes } else { no }]));
            }
            "rmmod" | "wait" => out.push(line(&[verb, arg])),
            _ => return None,
        }
    }
    Some(out)
}

/// A `modprobe` action: named modules of the maker's directory, or with `*` (or nothing) all of a partition's;
/// without a partition's name both, as MediaTek's script does (on Google's the generic kernel's are there already).
fn asked(words: &[&str]) -> Vec<Line> {
    let (system, maker) = ("/system_dlkm/lib/modules", "/vendor/lib/modules");
    let names: Vec<&str> = words.iter().copied().filter(|w| !matches!(*w, "-b" | "*" | "system" | "vendor")).collect();
    let of_system = words.first() == Some(&"system");
    if !names.is_empty() {
        let mut l = line(&["modprobe", "-d", if of_system { system } else { maker }]);
        l.extend(words.contains(&"-b").then(|| "-b".to_string()));
        l.extend(names.iter().map(|w| w.to_string()));
        return vec![l];
    }
    let of_maker = words.first() == Some(&"vendor");
    [(system, !of_maker), (maker, !of_system)].iter().filter(|(_, t)| *t).map(|(d, _)| line(&["modules", d])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::words;

    fn scripts(rc: &str) -> Scripts {
        let mut s = Scripts::default();
        s.parse("/vendor/etc/init/x.rc", rc);
        s
    }

    fn lines(l: &str, rc: &str, files: &[(&str, &str)]) -> Option<(Vec<String>, bool)> {
        let get = |n: &str| match n {
            "ro.hardware" => Some("cat".to_string()),
            "ro.fp" => Some("true".to_string()),
            _ => None,
        };
        let read = |p: &str| files.iter().find(|(n, _)| *n == p).map(|(_, t)| t.to_string());
        let r = loader(&words(l), &scripts(rc), &|s| crate::props::expand(s, &get), &|p| read(p).is_some(), &read)?;
        Some((r.lines.iter().map(|l| l.join(" ")).collect(), r.background))
    }

    #[test]
    fn modprobe_as_its_arguments_say() {
        let m = |l: &str| modprobe(&l.split_whitespace().collect::<Vec<_>>());
        let want = |dirs: &[&str], list: Option<&str>, names: &[&str], params: &str, blocklist| {
            Ok(Step::Modprobe(Modprobe {
                dirs: line(dirs),
                list: list.map(String::from),
                names: line(names),
                params: params.into(),
                blocklist,
            }))
        };
        assert_eq!(m("-a -d /v wlan exfat"), want(&["/v"], None, &["wlan", "exfat"], "", false));
        assert_eq!(m("-s -ab -d/v wlan"), want(&["/v"], None, &["wlan"], "", true));
        assert_eq!(m("-d /v perf mode=udp x=1"), want(&["/v"], None, &["perf"], "mode=udp x=1", false));
        assert_eq!(m("-a -d /v --all=/v/modules.load"), want(&["/v"], Some("/v/modules.load"), &[], "", false));
        assert_eq!(m("--dirname=/v --use-blocklist x"), want(&["/v"], None, &["x"], "", true));
        assert_eq!(m("-r -d /v zram"), Ok(Step::NotOurs("modprobe -r".into())), "nothing is taken out");
        assert_eq!(m("-l"), Ok(Step::NotOurs("modprobe -l".into())));
        for bad in ["", "-a -d /v", "-d", "a b x=1"] {
            assert!(m(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_line_that_runs_modprobe() {
        let l = "exec_background u:r:vendor_modprobe:s0 -- /vendor/bin/modprobe -a -d /vendor/lib/modules wlan";
        assert_eq!(lines(l, "", &[]), Some((vec!["modprobe -a -d /vendor/lib/modules wlan".into()], true)));
        let l = "exec - root root -- /system/bin/modprobe x_${ro.hardware}";
        assert_eq!(lines(l, "", &[]), Some((vec!["modprobe x_cat".into()], false)));
        for other in ["exec - -- /vendor/bin/other", "exec", "exec -- ", "start none", "write /x modprobe", "start"] {
            assert_eq!(lines(other, "", &[]), None, "{other}");
        }
        assert_eq!(lines("exec -- /vendor/bin/modprobe ${unset}", "", &[]), None);
    }

    #[test]
    fn lists_of_actions() {
        let rc = "service ins /vendor/bin/insmod.sh /vendor_dlkm/etc/init.insmod.${ro.hardware}.cfg\n oneshot\n\
                  service old /vendor/bin/old.sh\n oneshot\n";
        let sh = "#!/vendor/bin/sh\nif x; then\n  insmod $arg\n  setprop vendor.no 1\nfi\n";
        let cfg = "# modules\n\nmodprobe|system -b *\nmodprobe|vendor -b *\nmodprobe|-b *\nmodprobe|touch.ko\n\
                   insmod|/m/a.ko x=1\nsetprop|vendor.ready\nenable|/sys/x\ncondinsmod|ro.fp|one.ko|two.ko\nwait|/dev/x\n";
        let files = [
            ("/vendor/bin/insmod.sh", sh),
            ("/vendor_dlkm/etc/init.insmod.cat.cfg", cfg),
            (
                "/vendor/bin/old.sh",
                "#! /vendor/bin/sh\ncfg_file=\"/vendor/etc/i.cfg\"\ninsmod $n\nsetprop vendor.all 1\n",
            ),
            ("/vendor/etc/i.cfg", "insmod /vendor/lib/modules/wlan.ko\n"),
        ];
        let want = [
            "modules /system_dlkm/lib/modules",
            "modules /vendor/lib/modules",
            "modules /system_dlkm/lib/modules",
            "modules /vendor/lib/modules",
            "modprobe -d /vendor/lib/modules touch.ko",
            "insmod /m/a.ko x=1",
            "setprop vendor.ready 1",
            "write /sys/x 1",
            "modprobe -d /vendor/lib/modules one.ko",
            "wait /dev/x",
        ];
        assert_eq!(lines("start ins", rc, &files), Some((want.map(String::from).to_vec(), false)));
        // The list's name is in the script, which reports at its end whatever the list held.
        let want = vec!["insmod /vendor/lib/modules/wlan.ko".to_string(), "setprop vendor.all 1".into()];
        assert_eq!(lines("exec_start old", rc, &files), Some((want, false)));
    }

    #[test]
    fn scripts_that_load_a_directory() {
        let rc = "service all /vendor/bin/v.sh\nservice sam /vendor/bin/i.sh system_dlkm\nservice odd /vendor/bin/i.sh wifi\n";
        let v = "#! /vendor/bin/sh\n# /odm_dlkm/lib/modules\nA=\"/vendor/lib/modules\"\nB=\"/vendor_dlkm/lib/modules\"\n\
                 for d in $A $B; do\n\t${MODPROBE} -b -d $d\n\tsetprop vendor.all.modules.ready 1\n\tsetprop $x 1\ndone\nmodprobe\n";
        let files = [("/vendor/bin/v.sh", v), ("/vendor/bin/i.sh", "#!/vendor/bin/sh\nmodprobe -a\ninsmod\n")];
        let want =
            ["modules /vendor_dlkm/lib/modules", "modules /vendor/lib/modules", "setprop vendor.all.modules.ready 1"];
        assert_eq!(lines("start all", rc, &files), Some((want.map(String::from).to_vec(), false)));
        assert_eq!(lines("start sam", rc, &files), Some((vec!["modules /system_dlkm/lib/modules".into()], false)));
        assert_eq!(lines("start odd", rc, &files), None, "not understood: left out");
    }

    #[test]
    fn odd_bytes_are_left_out() {
        let rc = "service s /v.sh /c.cfg\n";
        for junk in ["", "\0", "|||", "modprobe|", "setprop", "condinsmod|a", "insmod", "\u{1}|x\n", "modprobe|-b"] {
            let script = format!("#!insmod modprobe {junk}");
            let _ = lines("start s", rc, &[("/v.sh", &script), ("/c.cfg", junk)]);
            let _ = lines("start s", rc, &[("/v.sh", junk), ("/c.cfg", junk)]);
            let _ = modprobe(&[junk, "-", "--", "-d", "-é", "--é"]);
        }
    }
}
