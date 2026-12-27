//! Vendor edge (D78): the settings the maker's drivers keep across restarts (`persist.vendor.*`, D145): what
//! Android's property service does with `/data/property`, for the maker's own names only.
//!
//! They come from the maker's processes, each set checked against the maker's policy first (D82). Attacker named: a
//! driver that was taken over could leave a bad setting for the next start. So nothing but its own names is kept,
//! their number and size have an end, and the file lies on the encrypted data, root's alone.
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Mutex;

pub const FILE: &str = "/data/lumen/vendor-settings";
const OURS: &str = "persist.vendor.";
/// A phone's makers set some tens.
const MOST: usize = 256;
const MAX_FILE: u64 = 64 * 1024;

/// Whether a setting of this name is kept.
pub fn keeps(name: &str) -> bool {
    name.starts_with(OURS) && props::valid_name(name) && name.len() <= 128
}

/// What is kept: this start's sets, and once data is open those of the starts before.
#[derive(Default)]
pub struct Kept {
    all: BTreeMap<String, String>,
    /// Data is open and the file was read: from now on a change is written.
    open: bool,
}

impl Kept {
    /// A setting was set.
    pub fn set(&mut self, name: &str, value: &str) {
        if !keeps(name) || value.contains(['\n', '\0']) || self.all.get(name).is_some_and(|v| v == value) {
            return;
        }
        if self.all.len() >= MOST && !self.all.contains_key(name) {
            return crate::log(&format!("{name}: not kept: {MOST} are"));
        }
        self.all.insert(name.into(), value.into());
        if self.open {
            write_soon(self.text());
        }
    }

    /// Data is open: the settings kept before, for the caller to set. One set anew in this start stays as it is.
    pub fn open(&mut self, file: &Path) -> Vec<(String, String)> {
        if self.open {
            return vec![];
        }
        let mut text = vec![];
        if let Ok(f) = std::fs::File::open(file) {
            let _ = f.take(MAX_FILE).read_to_end(&mut text);
        }
        let now = std::mem::take(&mut self.all);
        let old: Vec<(String, String)> = parse(&text).into_iter().filter(|(k, _)| !now.contains_key(k)).collect();
        self.all = old.iter().cloned().chain(now.clone()).take(MOST).collect();
        self.open = true;
        if !now.is_empty() {
            write_soon(self.text());
        }
        old
    }

    fn text(&self) -> String {
        self.all.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
    }
}

/// The settings in a kept file. A line that is none (cut off, or changed) is passed over.
fn parse(text: &[u8]) -> Vec<(String, String)> {
    // A last line without its end was cut off.
    let whole = text.iter().rposition(|b| *b == b'\n').and_then(|n| text.get(..n)).unwrap_or_default();
    whole
        .split(|b| *b == b'\n')
        .filter_map(|l| std::str::from_utf8(l).ok()?.split_once('='))
        .filter(|(k, v)| keeps(k) && v.len() < props::PROP_VALUE_MAX && !v.contains('\0'))
        .take(MOST)
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// The text waiting to be written, and whether a thread is at it.
static NEXT: Mutex<(Option<String>, bool)> = Mutex::new((None, false));

/// Writes the file on a thread of its own (init's loop never waits for the flash): the newest text, whatever came
/// while the one before was written.
fn write_soon(text: String) {
    let mut n = NEXT.lock().unwrap_or_else(|p| p.into_inner());
    n.0 = Some(text);
    if n.1 {
        return;
    }
    let go = std::thread::Builder::new().name("settings".into()).spawn(|| {
        loop {
            let text = {
                let mut n = NEXT.lock().unwrap_or_else(|p| p.into_inner());
                match n.0.take() {
                    Some(t) => t,
                    None => return n.1 = false,
                }
            };
            if let Err(e) = write(Path::new(FILE), &text) {
                crate::log(&format!("the maker's settings: not kept: {e}"));
            }
        }
    });
    match go {
        Ok(_) => n.1 = true,
        Err(e) => crate::log(&format!("the maker's settings: no thread to keep them: {e}")),
    }
}

/// Whole or not at all: a new file, on the flash before it takes the old one's place.
fn write(file: &Path, text: &str) -> std::io::Result<()> {
    let new = file.with_extension("new");
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_makers_settings_come_back_and_nothing_else_does() {
        let file = std::env::temp_dir().join(format!("lumen-persist-{}", std::process::id()));
        write(&file, "persist.vendor.a=1\npersist.vendor.b=x=y\npersist.sys.usb=adb\nro.secure=0\npersist.vendor.c=9")
            .unwrap();
        let mut k = Kept::default();
        k.set("persist.vendor.b", "new");
        k.set("persist.sys.locale", "x");
        k.set("persist.vendor.bad name", "x");
        // (The last line was cut off; what this start set itself stays.)
        assert_eq!(k.open(&file), [("persist.vendor.a".to_string(), "1".to_string())]);
        assert_eq!(k.text(), "persist.vendor.a=1\npersist.vendor.b=new\n");
        assert!(k.open(&file).is_empty(), "once");
        assert!(Kept::default().open(Path::new("/nonexistent/x")).is_empty());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_broken_file_and_too_many_settings_do_no_harm() {
        for b in [&b""[..], b"\n\n\n", b"=\n=x\n", b"\xff\xfe=\n", b"persist.vendor.=1\n", b"persist.vendor.a"] {
            assert!(parse(b).is_empty(), "{b:?}");
        }
        let long = format!("persist.vendor.a={}\n", "x".repeat(200));
        assert!(parse(long.as_bytes()).is_empty());
        let mut k = Kept::default();
        for i in 0..MOST + 50 {
            k.set(&format!("persist.vendor.n{i}"), "1");
        }
        assert_eq!(k.all.len(), MOST);
        k.set("persist.vendor.n0", "2");
        assert_eq!(k.all.get("persist.vendor.n0").map(String::as_str), Some("2"), "one that is kept still changes");
    }
}
