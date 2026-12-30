//! Notes (N1, D155): opens on the list. A note is text with lists to tick in it; it can be pinned, put in a folder, found
//! by its words, and the system reminds of it. Each note is a file of its own in the app's folder; a locked one is sealed
//! there, and its words are in memory only while it is open.

use lumenapp::kit::*;
use lumenapp::{Align, Enter, Event, Field, Radius, Role, TextRole, When, data};
use std::io;

const DAY: i64 = 86_400;
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MOST_NOTES: usize = 2000;
const MOST_FOLDERS: usize = 40;
/// Pieces of one note, and bytes of its title, a piece of text and a line of a list.
const MOST_PIECES: usize = 300;
const TITLE: u32 = 200;
const WORDS: u32 = 16 << 10;
const LINE: u32 = 1000;
/// The most a note's file is read of. (Its pieces together stay below it: [`Note::room`].)
const FILE: usize = 512 << 10;
/// Rows of the list shown before "Show more".
const ROWS: usize = 40;
/// The system keeps at most 32 reminders an app.
const MOST_REMINDERS: usize = 32;
/// How long after the last letter a note is written (it is, too, when it is left or the app goes out of sight).
const SOON: u32 = 2000;

/// Things that open into each other ([`View::morph`]), and keys.
const NEW: u64 = 1;
const FIND: u64 = 2;
const CHIPS: u64 = 3;
const MORE: u64 = 4;
const UNDO: u64 = 5;
const FOLDER: u64 = 6;
const REMIND: u64 = 7;
const TITLE_KEY: u64 = 8;
const PAGE: u64 = 9;
const HEAD: u64 = 10;
const NAME: u64 = 11;
const ROW: u64 = 1 << 32;
const PIECE: u64 = 1 << 33;

#[derive(Clone, Debug, PartialEq)]
enum What {
    Words(String),
    /// A line of a list, and whether it is ticked.
    Line(String, bool),
}

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    /// Its number on the screen, while the note is held.
    id: u64,
    what: What,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Note {
    id: u32,
    /// When it was last changed (seconds since 1970).
    changed: u64,
    title: String,
    /// The last is always text.
    pieces: Vec<Piece>,
    pinned: bool,
    /// 0: in none.
    folder: u32,
    /// When the system reminds of it; 0: never.
    remind: u64,
    /// Its file is sealed (D155): the owner's PIN opens it. Its title and pieces are here only while it is open.
    locked: bool,
}

/// What the owner's PIN was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    /// To open this locked note.
    Open(u32),
    /// To lock this one.
    Lock(u32),
}

#[derive(Clone, Debug, PartialEq)]
struct Folder {
    id: u32,
    name: String,
}

/// What lies over the page.
#[derive(Clone, Debug, PartialEq)]
enum Over {
    /// What can be done with this note of the list.
    About(u32),
    /// The folder of this note, and a new one's name as typed.
    Folder(u32, String),
    /// When to be reminded of this note: the day (0 today) and the digits of the time.
    Remind(u32, u8, Vec<u8>),
    /// What it means to lock this note: said once, before the first.
    Lock(u32),
}

#[derive(Default)]
struct Notes {
    now: u64,
    east: i32,
    notes: Vec<Note>,
    folders: Vec<Folder>,
    /// The folder shown; 0: all.
    shown: u32,
    find: String,
    rows: usize,
    open: Option<u32>,
    /// The piece the app put the cursor in, and the one last written in.
    focus: Option<u64>,
    last: Option<u64>,
    /// Numbers for pieces.
    next: u64,
    over: Option<Over>,
    /// The note just removed, until something else is done.
    gone: Option<Note>,
    /// Notes changed since they were written, and whether the list was.
    dirty: Vec<u32>,
    listed: bool,
    /// The owner said no to reminders.
    silent: bool,
    /// What the owner's PIN is asked for, and the number of that ask.
    asked: Option<Asked>,
    ask: u32,
    /// With no folder to keep them in: the locked notes' sealed files.
    sealed: Vec<(u32, Vec<u8>)>,
    /// The owner was told what locking means.
    told: bool,
    /// Something that went wrong, until something else is done.
    wrong: Option<&'static str>,
}

#[derive(Clone, Debug)]
enum Msg {
    New,
    Open(u32),
    Close,
    Find(Typed),
    Shown(usize),
    More,
    About(u32),
    Away,
    Pin(u32),
    Remove(u32),
    Undo,
    Title(Typed),
    Write(u64, Typed),
    Tick(u64),
    Drop(u64),
    /// A line of a list where the cursor was.
    List,
    Folders(u32),
    Name(Typed),
    Put(u32),
    RemoveFolder(u32),
    Remind(u32),
    Day(u8),
    Key(Pad),
    At(u64),
    Set,
    /// Locks the note, or takes its lock away; and yes to what locking means.
    Lock(u32),
    LockIt(u32),
}

/// A line of a file: line ends and the sign that stands for them written so that it stays one.
fn kept(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

fn unkept(s: &str) -> String {
    let (mut out, mut after) = (String::with_capacity(s.len()), false);
    for c in s.chars() {
        match (after, c) {
            (false, '\\') => {
                after = true;
                continue;
            }
            (true, 'n') => out.push('\n'),
            _ => out.push(c),
        }
        after = false;
    }
    out
}

/// At most `most` bytes of `s`, whole letters.
fn cut(mut s: String, most: u32) -> String {
    let mut n = s.len().min(most as usize);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    s.truncate(n);
    s
}

/// The day, month and year `days` after 1970-01-01.
fn date(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 2 } else { mp - 10 };
    (doy - (153 * mp + 2) / 5 + 1, usize::try_from(month).unwrap_or(0), yoe + era * 400 + i64::from(month < 2))
}

impl Note {
    fn words(&self) -> impl Iterator<Item = &str> {
        self.pieces.iter().map(|p| match &p.what {
            What::Words(s) | What::Line(s, _) => s.as_str(),
        })
    }

    fn empty(&self) -> bool {
        !self.locked && self.title.trim().is_empty() && self.words().all(|w| w.trim().is_empty())
    }

    fn lines(&self) -> impl Iterator<Item = &str> {
        self.words().flat_map(str::lines).map(str::trim).filter(|l| !l.is_empty())
    }

    /// Its title, or its first words. Of a locked one nothing is told.
    fn name(&self) -> String {
        if self.locked {
            return "Locked note".into();
        }
        let name = Some(self.title.trim()).filter(|t| !t.is_empty()).or_else(|| self.lines().next());
        cut(name.unwrap_or("New note").into(), 120)
    }

    /// What it says after its name.
    fn says(&self) -> String {
        let skip = usize::from(self.title.trim().is_empty());
        cut(self.lines().skip(skip).take(3).collect::<Vec<_>>().join(" · "), 160)
    }

    /// How many lines are ticked, of how many.
    fn ticked(&self) -> (usize, usize) {
        let on = |p: &Piece| if let What::Line(_, on) = p.what { Some(on) } else { None };
        (self.pieces.iter().filter_map(on).filter(|on| *on).count(), self.pieces.iter().filter_map(on).count())
    }

    fn has(&self, find: &str) -> bool {
        if self.locked {
            return false;
        }
        self.title.to_lowercase().contains(find) || self.words().any(|w| w.to_lowercase().contains(find))
    }

    /// Whether `more` bytes still fit in its file, each written as two at worst.
    fn room(&self, more: usize) -> bool {
        let now: usize = self.words().map(|w| w.len() + 8).sum();
        (now + more + TITLE as usize + 200) * 2 <= FILE
    }

    /// Its words go out of memory: only the sealed file has them.
    fn shut(&mut self) {
        self.title.clear();
        self.pieces.clear();
    }

    fn file(&self) -> String {
        let mut s = format!(
            "lumen-note 1\nchanged {}\npinned {}\nfolder {}\nremind {}\ntitle {}\n",
            self.changed,
            u8::from(self.pinned),
            self.folder,
            self.remind,
            kept(&self.title)
        );
        for p in &self.pieces {
            match &p.what {
                What::Words(w) => s += &format!("words {}\n", kept(w)),
                What::Line(w, on) => s += &format!("{} {}\n", if *on { "ticked" } else { "line" }, kept(w)),
            }
        }
        s
    }

    /// The note in a file; what does not read is left out. Its pieces have no numbers yet.
    fn read(id: u32, file: &str) -> Option<Note> {
        let mut lines = file.lines();
        lines.next().filter(|l| *l == "lumen-note 1")?;
        let mut n = Note { id, ..Default::default() };
        for l in lines {
            let (what, rest) = l.split_once(' ').unwrap_or((l, ""));
            let number = rest.parse().unwrap_or(0);
            let piece = match what {
                "changed" => {
                    n.changed = number;
                    continue;
                }
                "pinned" => {
                    n.pinned = number == 1;
                    continue;
                }
                "folder" => {
                    n.folder = u32::try_from(number).unwrap_or(0);
                    continue;
                }
                "remind" => {
                    n.remind = number;
                    continue;
                }
                "title" => {
                    n.title = cut(unkept(rest).replace('\n', " "), TITLE);
                    continue;
                }
                "words" => What::Words(cut(unkept(rest), WORDS)),
                "line" | "ticked" => What::Line(cut(unkept(rest).replace('\n', " "), LINE), what == "ticked"),
                _ => continue,
            };
            if n.pieces.len() < MOST_PIECES {
                n.pieces.push(Piece { id: 0, what: piece });
            }
        }
        Some(n)
    }
}

/// The minute of the day four digits mean, if there is one.
fn typed_minute(d: &[u8]) -> Option<i64> {
    let [a, b, c, e] = *d else { return None };
    let (h, m) = (i64::from(a) * 10 + i64::from(b), i64::from(c) * 10 + i64::from(e));
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl Notes {
    fn look(&mut self) {
        let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        self.now = d.as_secs();
        // A reminder that came is done.
        for n in self.notes.iter_mut().filter(|n| n.remind != 0 && n.remind <= self.now) {
            n.remind = 0;
            self.dirty.push(n.id);
        }
    }

    fn note(&self, id: u32) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    fn note_mut(&mut self, id: u32) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Gives every piece of `n` a number, and the text at its end that is always there.
    fn whole(&mut self, mut n: Note) -> Note {
        if !matches!(n.pieces.last(), Some(Piece { what: What::Words(_), .. })) {
            n.pieces.push(Piece { id: 0, what: What::Words(String::new()) });
        }
        for p in &mut n.pieces {
            p.id = self.number();
        }
        n
    }

    /// It was changed now: written soon.
    fn changed(&mut self, id: u32, sys: &mut Sys) -> io::Result<()> {
        let now = self.now;
        if let Some(n) = self.note_mut(id) {
            n.changed = now;
        }
        self.dirty.push(id);
        sys.tick(SOON)
    }

    /// Writes what changed. (With no folder, a run outside an installed app, nothing is kept.)
    fn write(&mut self, sys: &mut Sys) {
        self.dirty.sort_unstable();
        self.dirty.dedup();
        self.listed |= self.notes.iter().any(|n| n.locked && self.dirty.contains(&n.id));
        if data::dir().is_none() {
            for id in std::mem::take(&mut self.dirty) {
                let Some(n) = self.note(id).filter(|n| n.locked && !n.pieces.is_empty()) else { continue };
                match sys.seal(&format!("n{id}"), n.file().as_bytes()) {
                    Some(f) => {
                        self.sealed.retain(|s| s.0 != id);
                        self.sealed.push((id, f));
                    }
                    None => self.dirty.push(id),
                }
            }
            self.listed = false;
            return;
        }
        // The notes first: the list never names one that is not there.
        let left = std::mem::take(&mut self.dirty).into_iter().filter(|id| {
            let Some(n) = self.note(*id) else { return false };
            let name = format!("n{id}");
            let file = match n.locked {
                false => n.file().into_bytes(),
                // Shut: its file is as it was, and what else is known of it is in the list.
                true if n.pieces.is_empty() => return false,
                true => match sys.seal(&name, n.file().as_bytes()) {
                    Some(f) => f,
                    None => {
                        eprintln!("notes: a locked note is not kept: no key");
                        return true;
                    }
                },
            };
            data::write(&name, &file).inspect_err(|e| eprintln!("notes: {e}")).is_err()
        });
        self.dirty = left.collect();
        if self.listed {
            self.listed = data::write("list", self.list().as_bytes()).inspect_err(|e| eprintln!("notes: {e}")).is_err();
        }
    }

    fn list(&self) -> String {
        let mut s = format!("lumen-notes 1\nshown {}\n", self.shown);
        for f in &self.folders {
            s += &format!("folder {} {}\n", f.id, kept(&f.name));
        }
        if self.told {
            s += "told 1\n";
        }
        for n in &self.notes {
            // (What the list shows of a locked note is not in its sealed file alone.)
            s += &match n.locked {
                true => {
                    format!("locked {} {} {} {} {}\n", n.id, n.changed, u8::from(n.pinned), n.folder, n.remind)
                }
                false => format!("note {}\n", n.id),
            };
        }
        s
    }

    /// Takes up the list and its notes, read by `file`. Whether a note is locked its file says (the list may be older).
    fn take(&mut self, list: &str, file: impl Fn(u32) -> Option<Vec<u8>>) {
        for l in list.lines().skip(1) {
            let mut words = l.splitn(3, ' ');
            let (what, id, name) = (words.next(), words.next().and_then(|n| n.parse::<u32>().ok()), words.next());
            match (what, id) {
                (Some("shown"), Some(id)) => self.shown = id,
                (Some("folder"), Some(id)) if id > 0 && self.folders.len() < MOST_FOLDERS => {
                    if self.folders.iter().all(|f| f.id != id) {
                        self.folders.push(Folder { id, name: cut(unkept(name.unwrap_or("Folder")), 40) });
                    }
                }
                (Some("told"), Some(1)) => self.told = true,
                (Some("note" | "locked"), Some(id)) if self.note(id).is_none() && self.notes.len() < MOST_NOTES => {
                    let Some(f) = file(id) else { continue };
                    if lumenapp::is_sealed(&f) {
                        let mut more = name.unwrap_or_default().split(' ').map(|n| n.parse::<u64>().unwrap_or(0));
                        let mut next = || more.next().unwrap_or(0);
                        let (changed, pinned) = (next(), next() == 1);
                        let (folder, remind) = (u32::try_from(next()).unwrap_or(0), next());
                        self.notes.push(Note {
                            id,
                            changed,
                            pinned,
                            folder,
                            remind,
                            locked: true,
                            ..Default::default()
                        });
                    } else if let Some(n) = Note::read(id, &String::from_utf8_lossy(&f)) {
                        let n = self.whole(n);
                        self.notes.push(n);
                    }
                }
                _ => {}
            }
        }
        let known = |id: u32| self.folders.iter().any(|f| f.id == id);
        self.notes.iter_mut().filter(|n| !known(n.folder)).for_each(|n| n.folder = 0);
        if !known(self.shown) {
            self.shown = 0;
        }
    }

    /// The note removed last is gone for good.
    fn forget(&mut self, sys: &mut Sys) {
        let Some(n) = self.gone.take() else { return };
        // The list first: what it names is there.
        self.listed = true;
        self.write(sys);
        if data::dir().is_some()
            && let Err(e) = data::remove(&format!("n{}", n.id))
        {
            eprintln!("notes: {e}");
        }
    }

    fn ring(&self, id: u32, sys: &mut Sys) -> io::Result<()> {
        let n = self.note(id).filter(|n| n.remind > 0);
        sys.remind(id, &n.map_or(String::new(), |n| cut(n.name(), 60)), n.map(|n| When::At(n.remind)))
    }

    fn close(&mut self, sys: &mut Sys) -> io::Result<()> {
        (self.focus, self.last) = (None, None);
        let Some(id) = self.open.take() else { return Ok(()) };
        self.write(sys);
        self.shut(sys);
        // One nothing was written in was not made.
        if self.note(id).is_some_and(Note::empty) {
            self.notes.retain(|n| n.id != id);
            self.forget(sys);
            self.gone = Some(Note { id, ..Default::default() });
            self.forget(sys);
            sys.remind(id, "", None)?;
        }
        Ok(())
    }

    /// The locked notes' words leave the memory, and the key with them: the next needs the PIN again. One that could not be
    /// written stays, to be written again: nothing typed is lost for being locked.
    fn shut(&mut self, sys: &mut Sys) {
        let unwritten = &self.dirty;
        self.notes.iter_mut().filter(|n| n.locked && !unwritten.contains(&n.id)).for_each(Note::shut);
        if !self.notes.iter().any(|n| n.locked && !n.pieces.is_empty()) {
            sys.forget();
        }
    }

    fn ask(&mut self, what: Asked, why: &str, sys: &mut Sys) -> io::Result<()> {
        self.ask = self.ask.wrapping_add(1);
        self.asked = Some(what);
        sys.ask_secret(self.ask, why)
    }

    /// The owner gave the PIN.
    fn opened(&mut self, sys: &mut Sys) {
        let name = |id: u32| format!("n{id}");
        match self.asked.take() {
            Some(Asked::Lock(id)) => {
                let Some(n) = self.note_mut(id) else { return sys.forget() };
                n.locked = true;
                self.dirty.push(id);
                self.write(sys);
                if self.dirty.contains(&id) {
                    self.wrong = Some("This note could not be locked.");
                    if let Some(n) = self.note_mut(id) {
                        n.locked = false;
                    }
                }
                // Its reminder no longer says what it is about.
                if let Err(e) = self.ring(id, sys) {
                    eprintln!("notes: {e}");
                }
                if self.open != Some(id) {
                    self.shut(sys);
                }
            }
            Some(Asked::Open(id)) => {
                let file = match data::dir() {
                    Some(_) => data::read(&name(id), FILE + 1024).ok().flatten(),
                    None => self.sealed.iter().find(|s| s.0 == id).map(|s| s.1.clone()),
                };
                let words = file.and_then(|f| sys.open(&name(id), &f));
                let read = words.and_then(|w| Note::read(id, &String::from_utf8_lossy(&w)));
                match (read, self.note(id)) {
                    (Some(n), Some(o)) => {
                        // (When it was changed, its folder and the like may have changed while it was locked.)
                        let n = Note { title: n.title, pieces: n.pieces, ..o.clone() };
                        let n = self.whole(n);
                        self.notes.iter_mut().filter(|o| o.id == id).for_each(|o| *o = n.clone());
                        (self.open, self.focus, self.last) = (Some(id), None, None);
                    }
                    _ => {
                        self.wrong = Some("This note cannot be opened: its file is damaged.");
                        sys.forget();
                    }
                }
            }
            None => sys.forget(),
        }
    }

    /// The moment `minute` of the day `days` after today, by the owner's clock.
    fn moment(&self, days: i64, minute: i64) -> u64 {
        let local = self.now as i64 + i64::from(self.east);
        let t = (local.div_euclid(DAY) + days) * DAY + minute * 60 - i64::from(self.east);
        u64::try_from(t).unwrap_or(0)
    }

    /// A day in few words: "Today 14:05", "Tomorrow 09:00", "Wed 3 Mar", with the year when it is another.
    fn day(&self, t: u64, time: bool) -> String {
        let (at, now) = (t as i64 + i64::from(self.east), self.now as i64 + i64::from(self.east));
        let (d, today) = (at.div_euclid(DAY), now.div_euclid(DAY));
        let hm = format!("{:02}:{:02}", at.rem_euclid(DAY) / 3600, at.rem_euclid(DAY) / 60 % 60);
        let day = match d - today {
            0 if !time => return hm,
            0 => "Today".to_string(),
            1 => "Tomorrow".into(),
            -1 => "Yesterday".into(),
            _ => {
                let ((day, month, year), this) = (date(d), date(today).2);
                let week = DAYS.get(usize::try_from((d + 3).rem_euclid(7)).unwrap_or(0)).unwrap_or(&"");
                let year = if year == this { String::new() } else { format!(" {year}") };
                format!("{week} {day} {}{year}", MONTHS.get(month).unwrap_or(&""))
            }
        };
        if time { format!("{day} {hm}") } else { day }
    }

    // ---- views ----

    fn dim(words: impl Into<String>) -> View<Msg> {
        text(words).style(TextRole::Label).color(Role::OnSurfaceDim)
    }

    /// A note as a row of the list.
    fn row(&self, n: &Note) -> View<Msg> {
        let mut parts = vec![text(n.name()).style(TextRole::Subheading)];
        if n.locked {
            // Words behind frost: always the same two, so that they tell nothing.
            let line = |far: f32| column(vec![]).size(far, 10.0).fill(Role::Veil, Radius::Full);
            parts.push(column(vec![line(220.0), line(150.0)]).spacing(8.0).padding_each(0.0, 6.0, 0.0, 6.0));
        }
        let says = if n.locked { String::new() } else { n.says() };
        if !says.is_empty() {
            parts.push(text(says).style(TextRole::Body).color(Role::OnSurfaceDim));
        }
        let mut small = vec![self.day(n.changed, false)];
        if let (on, all @ 1..) = n.ticked()
            && !n.locked
        {
            small.push(format!("{on} of {all} done"));
        }
        if let Some(f) = self.folders.iter().find(|f| f.id == n.folder && self.shown == 0) {
            small.push(f.name.clone());
        }
        if n.remind > 0 {
            small.push(format!("Reminder {}", self.day(n.remind, true)));
        }
        parts.push(text(small.join(" · ")).style(TextRole::Caption).color(Role::OnSurfaceDim));
        column(parts).spacing(4.0).padding_each(18.0, 14.0, 18.0, 14.0).fill(Role::Surface, Radius::L)
    }

    /// The notes to show, the newest first.
    fn found(&self) -> Vec<&Note> {
        let find = self.find.trim().to_lowercase();
        let here = |n: &&Note| self.shown == 0 || n.folder == self.shown;
        let mut all: Vec<&Note> = self.notes.iter().filter(here).filter(|n| find.is_empty() || n.has(&find)).collect();
        all.sort_by_key(|n| (std::cmp::Reverse(n.pinned), std::cmp::Reverse(n.changed), n.id));
        all
    }

    fn list_page(&self) -> View<Msg> {
        let mut all = vec![];
        if !self.notes.is_empty() {
            all.push(field(&self.find, "Search", Msg::Find).enter(Enter::Search).limit(100).key(FIND));
        }
        if !self.folders.is_empty() {
            let names: Vec<&str> = std::iter::once("All").chain(self.folders.iter().map(|f| f.name.as_str())).collect();
            let used = self.folders.iter().position(|f| f.id == self.shown).map_or(0, |i| i + 1);
            all.push(chips(&names, used, Msg::Shown).key(CHIPS));
        }
        let found = self.found();
        let some_pinned = found.iter().any(|n| n.pinned);
        let mut was = None;
        for n in found.iter().take(self.rows.max(ROWS)) {
            if some_pinned && was != Some(n.pinned) {
                was = Some(n.pinned);
                let word = if n.pinned { "Pinned" } else { "Others" };
                all.push(Notes::dim(word).padding_each(6.0, 4.0, 0.0, 0.0).key(MORE + 20 + u64::from(n.pinned)));
            }
            let k = ROW + u64::from(n.id);
            all.push(self.row(n).key(k).morph(k).on_tap(Msg::Open(n.id)).on_long(Msg::About(n.id)));
        }
        if found.len() > self.rows.max(ROWS) {
            all.push(button("Show more", Msg::More).key(MORE));
        }
        if found.is_empty() {
            let (big, small) = match (self.notes.is_empty(), self.find.trim().is_empty()) {
                (true, _) => ("Nothing written yet", "Tap New note below: a thought, a list, anything."),
                (_, false) => ("Nothing found", "No note here has these words."),
                _ => ("An empty folder", "Hold a note in All to put it here."),
            };
            let big = text(big).style(TextRole::Heading).align(Align::Center);
            all.push(
                column(vec![big, Notes::dim(small).align(Align::Center)]).spacing(6.0).padding(36.0).key(MORE + 1),
            );
        }
        if let Some(w) = self.wrong {
            all.insert(0, text(w).style(TextRole::Label).color(Role::Danger).key(MORE + 2));
        }
        let foot = match &self.gone {
            Some(n) => {
                let words =
                    text(format!("Removed: {}", cut(n.name(), 24))).style(TextRole::Body).width(Size::Grow(1.0));
                bar(vec![words, Notes::pill("Undo", Msg::Undo)]).key(UNDO)
            }
            None => main_button("New note", Msg::New).key(NEW).morph(NEW),
        };
        titled("Notes", vec![], all, Some(foot))
    }

    fn pill(words: &str, m: Msg) -> View<Msg> {
        let w = text(words).style(TextRole::Label).bold().align(Align::Center);
        let v = column(vec![w]).main(Main::Center).height(Size::Fixed(48.0)).padding_each(16.0, 0.0, 16.0, 0.0);
        v.fill(Role::Veil, Radius::Full).on_tap(m)
    }

    fn piece(&self, p: &Piece, only: bool) -> View<Msg> {
        let id = p.id;
        let look = |hint: &str, words: &str, limit: u32| {
            let f = Field { text: words.into(), hint: hint.into(), limit, ..Default::default() };
            text("").style(TextRole::BodyLarge).typed(f, move |t| Msg::Write(id, t)).focus(self.focus == Some(id))
        };
        match &p.what {
            What::Words(w) => {
                look(if only { "Write something" } else { "" }, w, WORDS).many().padding_each(6.0, 6.0, 6.0, 6.0)
            }
            What::Line(w, on) => {
                let words = look("One more", w, LINE).enter(Enter::Next).width(Size::Grow(1.0));
                let words = if *on { words.color(Role::OnSurfaceDim) } else { words };
                let x = text("×").text_size(22.0).color(Role::OnSurfaceFaint).align(Align::Center);
                let x = column(vec![x]).main(Main::Center).size(48.0, 48.0).on_tap(Msg::Drop(id));
                let words = words.padding_each(2.0, 13.0, 2.0, 11.0);
                row(vec![check(*on, Msg::Tick(id)), words, x]).cross(Cross::Start)
            }
        }
        .key(PIECE + id)
    }

    fn note_page(&self, n: &Note) -> View<Msg> {
        let head = row(vec![
            Notes::pill("Done", Msg::Close),
            spacer(),
            // (Pinning is in the list, where it shows: hold the note.)
            Notes::pill(if n.locked { "Unlock" } else { "Lock" }, Msg::Lock(n.id)),
            Notes::pill("Remove", Msg::Remove(n.id)),
        ]);
        let title = Field {
            text: n.title.clone(),
            hint: "Title".into(),
            limit: TITLE,
            enter: Enter::Next,
            ..Default::default()
        };
        let title = text("").style(TextRole::Title).typed(title, Msg::Title).padding_each(6.0, 4.0, 6.0, 4.0);
        let only = n.pieces.len() == 1;
        let last = n.pieces.len().saturating_sub(1);
        let mut parts = vec![title.key(TITLE_KEY)];
        for (i, p) in n.pieces.iter().enumerate() {
            let v = self.piece(p, only);
            // (Under the last words is room to tap in.)
            parts.push(if i == last { v.padding_each(6.0, 6.0, 6.0, 220.0) } else { v });
        }
        let folder = self.folders.iter().find(|f| f.id == n.folder).map_or("Folder", |f| f.name.as_str());
        let remind = if n.remind > 0 { self.day(n.remind, true) } else { "Remind".into() };
        let tools = row(vec![
            Notes::pill("+ List", Msg::List),
            Notes::pill(&remind, Msg::Remind(n.id)).morph(REMIND).width(Size::Grow(1.0)),
            Notes::pill(&cut(folder.into(), 14), Msg::Folders(n.id)).morph(FOLDER).width(Size::Grow(1.0)),
        ]);
        let page = column(vec![
            head.spacing(8.0).cross(Cross::Center).key(HEAD),
            column(parts).spacing(2.0).scroll().grow(1.0).key(PAGE),
            tools.spacing(8.0).cross(Cross::Center).key(HEAD + 1),
        ]);
        page.spacing(10.0).padding(12.0).grow(1.0).fill(Role::Bar, Radius::Xl)
    }

    fn folder_sheet(&self, id: u32, name: &str) -> View<Msg> {
        let used = self.note(id).map_or(0, |n| n.folder);
        let line = |f: u32, words: &str| {
            let word = text(words).style(TextRole::Subheading).width(Size::Grow(1.0));
            let mut parts = vec![word.color(if f == used { Role::OnAccentSoft } else { Role::OnSurface })];
            if f != 0 {
                let x = text("×").text_size(22.0).color(Role::OnSurfaceDim).align(Align::Center);
                parts.push(column(vec![x]).main(Main::Center).size(48.0, 48.0).on_tap(Msg::RemoveFolder(f)));
            }
            let r = row(parts).cross(Cross::Center).height(Size::Fixed(52.0)).padding_each(16.0, 0.0, 4.0, 0.0);
            let fill = if f == used { Role::AccentSoft } else { Role::Veil };
            r.fill(fill, Radius::M).on_tap(Msg::Put(f)).key(ROW + u64::from(f))
        };
        let mut lines = vec![line(0, "No folder")];
        lines.extend(self.folders.iter().map(|f| line(f.id, &f.name)));
        // (As high as it needs, up to five rows and a bit: the rest is scrolled to.)
        let high = (lines.len() as f32 * 60.0 - 8.0).min(320.0);
        let mut parts = vec![
            text("Folder").style(TextRole::Heading),
            column(lines).spacing(8.0).scroll().height(Size::Fixed(high)).key(CHIPS),
        ];
        if self.folders.len() < MOST_FOLDERS {
            parts.push(field(name, "New folder", Msg::Name).enter(Enter::Add).limit(40).key(NAME));
        }
        card_over(parts)
    }

    /// What the owner must know before the first note is locked.
    fn lock_sheet(id: u32) -> View<Msg> {
        card_over(vec![
            text("Lock this note?").style(TextRole::Heading),
            text("Your PIN opens it. The list only says that there is a locked note, and search does not find it.")
                .style(TextRole::Body),
            text("If you lose your PIN, this note is lost too. Nobody can open it for you.")
                .style(TextRole::Body)
                .bold(),
            row(vec![
                button("Not now", Msg::Away).width(Size::Grow(1.0)),
                main_button("Lock it", Msg::LockIt(id)).width(Size::Grow(1.0)),
            ])
            .spacing(12.0),
        ])
    }

    fn remind_sheet(&self, id: u32, day: u8, digits: &[u8]) -> View<Msg> {
        let mut parts = vec![text("Remind me").style(TextRole::Heading)];
        let has = self.note(id).is_some_and(|n| n.remind > 0);
        let full = self.notes.iter().filter(|n| n.remind > 0 && n.id != id).count() >= MOST_REMINDERS;
        if self.silent {
            parts.push(Notes::dim("Reminders are off for Notes: allow them in Settings > Apps > Notes."));
        } else if full {
            parts.push(Notes::dim(format!("There are {MOST_REMINDERS} reminders already: the most there can be.")));
        }
        let evening = self.moment(0, 19 * 60);
        let quick = [
            ("In an hour", self.now + 3600),
            match evening > self.now + 600 {
                true => ("This evening", evening),
                false => ("Tomorrow evening", self.moment(1, 19 * 60)),
            },
            ("Tomorrow morning", self.moment(1, 9 * 60)),
            ("In a week", self.moment(7, 9 * 60)),
        ];
        let quick = quick.map(|(words, t)| {
            let w = text(words).style(TextRole::Label).bold().align(Align::Center);
            let v = column(vec![w]).main(Main::Center).height(Size::Fixed(48.0)).width(Size::Grow(1.0));
            v.fill(Role::Veil, Radius::Full).on_tap(Msg::At(t)).disabled(full)
        });
        let [a, b, c, d] = quick;
        parts.push(column(vec![row(vec![a, b]).spacing(8.0), row(vec![c, d]).spacing(8.0)]).spacing(8.0));
        let today = (self.now as i64 + i64::from(self.east)).div_euclid(DAY);
        let names: Vec<String> = (0..14)
            .map(|n| match n {
                0 => "Today".into(),
                1 => "Tomorrow".into(),
                n => {
                    let week = DAYS.get(usize::try_from((today + n + 3).rem_euclid(7)).unwrap_or(0)).unwrap_or(&"");
                    format!("{week} {}", date(today + n).0)
                }
            })
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        parts.push(chips(&names, day.into(), |i| Msg::Day(u8::try_from(i).unwrap_or(0))).key(CHIPS));
        let digit = |i: usize| digits.get(i).copied().unwrap_or(0);
        let shown = format!("{}{}:{}{}", digit(0), digit(1), digit(2), digit(3));
        let at = typed_minute(digits).map(|m| self.moment(day.into(), m)).filter(|t| *t > self.now);
        let ink = match digits.len() {
            4 if at.is_none() => Role::Danger,
            4 => Role::OnSurface,
            _ => Role::OnSurfaceFaint,
        };
        parts.push(text(shown).text_size(44.0).bold().color(ink).align(Align::Center));
        parts.push(pad("", Msg::Key));
        let mut last = vec![main_button("Set", Msg::Set).disabled(at.is_none() || full).width(Size::Grow(1.0))];
        if has {
            last.insert(0, button("No reminder", Msg::At(0)).width(Size::Grow(1.0)));
        }
        parts.push(row(last).spacing(12.0));
        card_over(parts)
    }

    /// Puts a line of a list after piece `at`, or in its place when that is empty text; the cursor goes there.
    fn new_line(&mut self, at: Option<u64>, sys: &mut Sys) -> io::Result<()> {
        let id = self.number();
        let Some(n) = self.open.and_then(|o| self.note_mut(o)) else { return Ok(()) };
        // (Two more: the line, and text at the end.)
        if n.pieces.len() + 2 > MOST_PIECES || !n.room(16) {
            return Ok(());
        }
        let i = at.and_then(|a| n.pieces.iter().position(|p| p.id == a)).unwrap_or(n.pieces.len().saturating_sub(1));
        let blank = matches!(n.pieces.get(i), Some(Piece { what: What::Words(w), .. }) if w.trim().is_empty());
        let i = if blank { i } else { i + 1 };
        n.pieces.insert(i.min(n.pieces.len()), Piece { id, what: What::Line(String::new(), false) });
        let note = n.id;
        self.mend(note);
        (self.focus, self.last) = (Some(id), Some(id));
        self.changed(note, sys)
    }

    /// Text at the end of the note, and no two texts next to each other where they fit in one.
    fn mend(&mut self, id: u32) {
        let fresh = self.number();
        let Some(n) = self.note_mut(id) else { return };
        let mut i = 1;
        while let [Some(a), Some(b)] = [n.pieces.get(i - 1), n.pieces.get(i)] {
            let both = match (&a.what, &b.what) {
                (What::Words(a), What::Words(b)) if a.len() + b.len() < WORDS as usize => {
                    Some(if a.is_empty() || b.is_empty() { format!("{a}{b}") } else { format!("{a}\n{b}") })
                }
                _ => None,
            };
            match both {
                // (The later one stays: it may have the cursor.)
                Some(w) => {
                    n.pieces.remove(i - 1);
                    if let Some(p) = n.pieces.get_mut(i - 1) {
                        p.what = What::Words(w);
                    }
                }
                None => i += 1,
            }
        }
        if !matches!(n.pieces.last(), Some(Piece { what: What::Words(_), .. })) {
            n.pieces.push(Piece { id: fresh, what: What::Words(String::new()) });
        }
    }
}

impl App for Notes {
    type Msg = Msg;

    fn view(&self, _room: (f32, f32)) -> View<Msg> {
        let mut open = vec![self.list_page()];
        if let Some(n) = self.open.and_then(|id| self.note(id)) {
            // It opens out of its row; a new one out of the button.
            let thing = if self.dirty.is_empty() && n.empty() { NEW } else { ROW + u64::from(n.id) };
            open.push(self.note_page(n).morph(thing).key(ROW + u64::from(n.id)));
        }
        let page = pages(open);
        let (about, card) = match &self.over {
            Some(Over::About(id)) => {
                let about = self.note(*id).map(|n| {
                    let pin = if n.pinned { "Unpin" } else { "Pin to the top" };
                    let acts = [(pin, Msg::Pin(*id)), ("Folder", Msg::Folders(*id)), ("Remind me", Msg::Remind(*id))];
                    // (The lock of a shut one is taken away inside it.)
                    let lock = (!n.locked).then_some(("Lock", Msg::Lock(*id)));
                    let acts = acts.into_iter().chain(lock).chain([("Remove", Msg::Remove(*id))]);
                    let acts = acts.map(|(w, m)| (w.to_string(), m)).collect();
                    About { thing: ROW + u64::from(*id), lifted: self.row(n), acts }
                });
                (about, None)
            }
            Some(Over::Folder(id, name)) => (None, Some(self.folder_sheet(*id, name).morph(FOLDER))),
            Some(Over::Remind(id, day, digits)) => (None, Some(self.remind_sheet(*id, *day, digits).morph(REMIND))),
            Some(Over::Lock(id)) => (None, Some(Notes::lock_sheet(*id))),
            None => (None, None),
        };
        menu(sheet(page, card, Msg::Away), about, Msg::Away)
    }

    fn update(&mut self, m: Msg, sys: &mut Sys) -> io::Result<()> {
        self.look();
        // What was removed can be taken back until something else is done.
        if !matches!(m, Msg::Undo) {
            self.forget(sys);
        }
        self.wrong = None;
        match m {
            Msg::New if self.notes.len() < MOST_NOTES => {
                let id = (1..).find(|n| self.note(*n).is_none()).unwrap_or(0);
                let n = self.whole(Note { id, changed: self.now, folder: self.shown, ..Default::default() });
                self.focus = n.pieces.last().map(|p| p.id);
                self.last = self.focus;
                self.notes.push(n);
                (self.open, self.listed) = (Some(id), true);
            }
            Msg::New => {}
            Msg::Open(id) if self.note(id).is_some_and(|n| n.locked) => {
                self.ask(Asked::Open(id), "To open this locked note", sys)?;
            }
            Msg::Open(id) => (self.open, self.focus, self.last) = (Some(id), None, None),
            Msg::Close => self.close(sys)?,
            Msg::Find(t) => (self.find, self.rows) = (t.text, ROWS),
            Msg::Shown(i) => {
                self.shown = i.checked_sub(1).and_then(|i| self.folders.get(i)).map_or(0, |f| f.id);
                (self.rows, self.listed) = (ROWS, true);
            }
            Msg::More => self.rows = self.rows.max(ROWS) + ROWS,
            Msg::About(id) => self.over = Some(Over::About(id)),
            Msg::Away => self.over = None,
            Msg::Pin(id) => {
                self.over = None;
                if let Some(n) = self.note_mut(id) {
                    n.pinned = !n.pinned;
                }
                self.dirty.push(id);
                self.write(sys);
            }
            Msg::Remove(id) => {
                (self.over, self.open, self.focus, self.last) = (None, None, None, None);
                self.write(sys);
                self.shut(sys);
                if let Some(i) = self.notes.iter().position(|n| n.id == id) {
                    let n = self.notes.remove(i);
                    self.gone = Some(n).filter(|n| !n.empty());
                    self.ring(id, sys)?;
                }
            }
            Msg::Undo => {
                if let Some(n) = self.gone.take() {
                    let id = n.id;
                    self.notes.push(n);
                    self.dirty.push(id);
                    self.listed = true;
                    self.ring(id, sys)?;
                }
                self.write(sys);
            }
            Msg::Title(t) => {
                let Some(id) = self.open else { return Ok(()) };
                if let Some(n) = self.note_mut(id) {
                    n.title = t.text;
                    if t.enter {
                        self.focus = self.note(id).and_then(|n| n.pieces.first()).map(|p| p.id);
                    }
                }
                self.changed(id, sys)?;
            }
            Msg::Write(id, t) => {
                self.last = Some(id);
                let Some(n) = self.open.and_then(|o| self.note_mut(o)) else { return Ok(()) };
                let note = n.id;
                // (Full: the field goes back to what it was.)
                let Some(i) = n.pieces.iter().position(|p| p.id == id) else { return Ok(()) };
                let old = n.words().nth(i).map_or(0, str::len);
                let fits = t.text.len() <= old || n.room(t.text.len() - old);
                let Some(p) = n.pieces.get_mut(i).filter(|_| fits) else { return Ok(()) };
                match &mut p.what {
                    What::Words(w) => *w = t.text,
                    // Enter on an empty line ends the list: writing goes on under it.
                    What::Line(..) if t.enter && t.text.trim().is_empty() => {
                        n.pieces.remove(i);
                        let after = matches!(n.pieces.get(i), Some(Piece { what: What::Words(_), .. }));
                        if !after {
                            n.pieces.insert(i, Piece { id, what: What::Words(String::new()) });
                        }
                        self.focus = self.note(note).and_then(|n| n.pieces.get(i)).map(|p| p.id);
                        self.last = self.focus;
                        self.mend(note);
                    }
                    What::Line(w, _) => {
                        *w = t.text;
                        if t.enter {
                            return self.new_line(Some(id), sys);
                        }
                    }
                }
                self.changed(note, sys)?;
            }
            Msg::Tick(id) => {
                let Some(n) = self.open.and_then(|o| self.note_mut(o)) else { return Ok(()) };
                let note = n.id;
                if let Some(Piece { what: What::Line(_, on), .. }) = n.pieces.iter_mut().find(|p| p.id == id) {
                    *on = !*on;
                }
                self.changed(note, sys)?;
            }
            Msg::Drop(id) => {
                let Some(n) = self.open.and_then(|o| self.note_mut(o)) else { return Ok(()) };
                n.pieces.retain(|p| p.id != id);
                let note = n.id;
                self.mend(note);
                self.changed(note, sys)?;
            }
            Msg::List => self.new_line(self.last, sys)?,
            Msg::Folders(id) => self.over = Some(Over::Folder(id, String::new())),
            Msg::Name(t) => {
                let Some(Over::Folder(note, name)) = &mut self.over else { return Ok(()) };
                let (note, new) = (*note, t.text.trim().to_string());
                *name = t.text;
                if t.enter && !new.is_empty() && self.folders.len() < MOST_FOLDERS {
                    // One of that name is there already: that one.
                    let old = self.folders.iter().find(|f| f.name == new).map(|f| f.id);
                    let id = old.or_else(|| (1..).find(|n| self.folders.iter().all(|f| f.id != *n))).unwrap_or(0);
                    if old.is_none() {
                        self.folders.push(Folder { id, name: new });
                    }
                    self.over = Some(Over::Folder(note, String::new()));
                    return self.update(Msg::Put(id), sys);
                }
            }
            Msg::Put(folder) => {
                let Some(Over::Folder(id, _)) = self.over.take() else { return Ok(()) };
                if let Some(n) = self.note_mut(id) {
                    n.folder = folder;
                }
                self.dirty.push(id);
                self.listed = true;
                self.write(sys);
            }
            // Its notes stay, in none.
            Msg::RemoveFolder(f) => {
                self.folders.retain(|x| x.id != f);
                for n in self.notes.iter_mut().filter(|n| n.folder == f) {
                    n.folder = 0;
                    self.dirty.push(n.id);
                }
                if self.shown == f {
                    self.shown = 0;
                }
                self.listed = true;
                self.write(sys);
            }
            Msg::Lock(id) => {
                self.over = None;
                match self.note(id).map(|n| (n.locked, n.pieces.is_empty())) {
                    // Open, so the owner gave the PIN: written as any other from now on.
                    Some((true, false)) => {
                        if let Some(n) = self.note_mut(id) {
                            n.locked = false;
                        }
                        self.dirty.push(id);
                        self.listed = true;
                        self.write(sys);
                        self.ring(id, sys)?;
                        sys.forget();
                    }
                    Some((false, _)) if self.told => return self.update(Msg::LockIt(id), sys),
                    Some((false, _)) => self.over = Some(Over::Lock(id)),
                    _ => {}
                }
            }
            Msg::LockIt(id) => {
                (self.over, self.told, self.listed) = (None, true, true);
                self.ask(Asked::Lock(id), "To lock this note", sys)?;
            }
            Msg::Remind(id) => self.over = Some(Over::Remind(id, 0, vec![])),
            Msg::Day(d) => {
                if let Some(Over::Remind(_, day, _)) = &mut self.over {
                    *day = d;
                }
            }
            Msg::Key(k) => {
                if let Some(Over::Remind(_, _, digits)) = &mut self.over {
                    match k {
                        Pad::Digit(d) if digits.len() >= 4 => *digits = vec![d],
                        Pad::Digit(d) => digits.push(d),
                        Pad::Delete => drop(digits.pop()),
                        _ => {}
                    }
                }
            }
            Msg::Set => {
                let Some(Over::Remind(_, day, digits)) = &self.over else { return Ok(()) };
                let at = typed_minute(digits).map(|m| self.moment((*day).into(), m)).filter(|t| *t > self.now);
                if let Some(t) = at {
                    return self.update(Msg::At(t), sys);
                }
            }
            Msg::At(t) => {
                let Some(Over::Remind(id, ..)) = self.over.take() else { return Ok(()) };
                if let Some(n) = self.note_mut(id) {
                    n.remind = t;
                }
                self.dirty.push(id);
                self.write(sys);
                self.ring(id, sys)?;
            }
        }
        Ok(())
    }

    fn event(&mut self, e: Event, sys: &mut Sys) -> io::Result<()> {
        self.look();
        match e {
            Event::Tick => {
                self.write(sys);
                sys.tick(0)?;
            }
            Event::Hidden => {
                self.forget(sys);
                self.write(sys);
                // Out of sight a locked note is locked.
                if self.open.and_then(|id| self.note(id)).is_some_and(|n| n.locked) {
                    self.over = None;
                    self.close(sys)?;
                }
                self.shut(sys);
            }
            Event::Secret(n) if n == self.ask => self.opened(sys),
            Event::Secret(_) => sys.forget(),
            Event::Denied(n) if n == self.ask => self.asked = None,
            Event::Alarms(yes) => self.silent = !yes,
            Event::Zone => self.east = sys.zone(),
            _ => {}
        }
        Ok(())
    }

    fn start(&mut self, sys: &mut Sys) -> io::Result<()> {
        self.east = sys.zone();
        // (A sealed one is a little longer than what is in it.)
        let read = |n: &str| data::read(n, FILE + 1024).ok().flatten();
        if let Some(list) = read("list") {
            self.take(&String::from_utf8_lossy(&list), |id| read(&format!("n{id}")));
        }
        self.look();
        #[cfg(not(unix))]
        self.example();
        Ok(())
    }
}

/// In a browser there is no folder: some notes to look at, a day apart.
#[cfg(not(unix))]
impl Notes {
    fn example(&mut self) {
        let all = [include_str!("../example/n1"), include_str!("../example/n2"), include_str!("../example/n3")];
        let file = |id: u32| all.get(usize::try_from(id).ok()?.checked_sub(1)?).map(|s| s.as_bytes().to_vec());
        self.take(include_str!("../example/list"), file);
        for n in &mut self.notes {
            n.changed = self.now.saturating_sub(600 + 86_400 * u64::from(n.id - 1));
        }
    }
}

pub fn main() {
    lumenapp::kit::main("notes", Notes::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(pieces: Vec<What>) -> Note {
        let pieces = pieces.into_iter().enumerate().map(|(i, what)| Piece { id: i as u64 + 1, what }).collect();
        Note {
            id: 7,
            changed: 9,
            title: "A \\n title".into(),
            pieces,
            pinned: true,
            folder: 2,
            remind: 5,
            locked: false,
        }
    }

    #[test]
    fn a_note_comes_back_from_its_file_and_a_broken_one_as_far_as_it_reads() {
        let n = note(vec![
            What::Words("one\n\ntwo \\ three\\n".into()),
            What::Line("milk".into(), true),
            What::Line("".into(), false),
            What::Words("".into()),
        ]);
        let mut back = Note::read(7, &n.file()).unwrap();
        assert!(back.pieces.iter().all(|p| p.id == 0));
        back.pieces.iter_mut().enumerate().for_each(|(i, p)| p.id = i as u64 + 1);
        assert_eq!(back, n);
        assert_eq!(Note::read(1, "something else\nwords a"), None);
        let bad = Note::read(1, "lumen-note 1\nchanged x\nfolder -1\nwords\nline a\\\nnonsense\n\u{fffd}").unwrap();
        assert_eq!((bad.changed, bad.folder, bad.pieces.len()), (0, 0, 2));
        let long = format!("lumen-note 1\n{}title {}\n", "line x\n".repeat(5000), "é".repeat(500));
        let long = Note::read(1, &long).unwrap();
        assert_eq!((long.pieces.len(), long.title.len()), (MOST_PIECES, 200));
    }

    #[test]
    fn the_list_comes_back_with_its_folders_and_names_nothing_twice() {
        let mut a = Notes { shown: 2, folders: vec![Folder { id: 2, name: "Work home".into() }], ..Default::default() };
        a.notes.push(note(vec![What::Line("x".into(), false)]));
        let mut b = Notes::default();
        b.take(&(a.list() + "note 7\nfolder 2 again\nnote 8\nnote x\n"), |id| {
            (id == 7).then(|| a.notes[0].file().into_bytes())
        });
        assert_eq!((b.notes.len(), b.shown, &b.folders), (1, 2, &a.folders));
        assert_eq!(b.notes[0].pieces.len(), 2, "text at its end");
        let mut c = Notes::default();
        c.take("lumen-notes 1\nshown 9\nnote 7", |_| Some(a.notes[0].file().into_bytes()));
        assert_eq!((c.shown, c.notes[0].folder), (0, 0), "a folder that is not there");
    }

    #[test]
    fn a_locked_note_tells_only_that_it_is_there() {
        let mut a = Notes {
            now: 1_798_416_000,
            told: true,
            folders: vec![Folder { id: 2, name: "F".into() }],
            ..Default::default()
        };
        a.notes.push(Note { locked: true, ..note(vec![What::Words("the secret".into())]) });
        let list = a.list();
        assert!(!list.contains("title") && !list.contains("secret"), "{list}");
        assert_eq!(a.notes[0].name(), "Locked note");
        assert!(!a.notes[0].has("secret") && !a.notes[0].has("locked"));
        // Read again: its file is sealed, and what the list shows comes from the list.
        let mut b = Notes::default();
        b.take(&list, |_| Some(b"LSEAL\x01\0\0and what is sealed".to_vec()));
        a.notes[0].shut();
        assert_eq!((&b.notes, b.told), (&a.notes, true));
        assert!(!b.notes[0].empty(), "one that is shut is not one nothing was written in");
        b.view((312.0, 600.0));
        // The list was written before the lock, or after it was taken away: the file says which it is.
        let mut c = Notes::default();
        c.take("lumen-notes 1\nnote 7\n", |_| Some(b"LSEAL\x01\0\0x".to_vec()));
        assert!(c.notes[0].locked);
        let mut d = Notes::default();
        let plain = note(vec![What::Words("plain".into())]).file().into_bytes();
        d.take(&list, |_| Some(plain.clone()));
        assert!(!d.notes[0].locked && d.notes[0].has("plain"));
    }

    #[test]
    fn texts_that_meet_become_one_and_text_ends_every_note() {
        let mut a = Notes { next: 10, ..Default::default() };
        let words = |s: &str| What::Words(s.into());
        a.notes.push(note(vec![words("a"), words(""), words("b"), What::Line("l".into(), false)]));
        a.mend(7);
        let all: Vec<&What> = a.notes[0].pieces.iter().map(|p| &p.what).collect();
        assert_eq!(all, [&words("a\nb"), &What::Line("l".into(), false), &words("")]);
        assert_eq!(a.notes[0].pieces[0].id, 3);
    }

    #[test]
    fn dates_and_days() {
        assert_eq!((date(0), date(19_782), date(20_816)), ((1, 0, 1970), (29, 1, 2024), (29, 11, 2026)));
        // 2026-12-29 12:00 UTC, an hour east.
        let a = Notes { now: 20_816 * 86_400 + 43_200, east: 3600, ..Default::default() };
        assert_eq!(a.day(a.now, false), "13:00");
        assert_eq!(
            (a.day(a.moment(1, 540), true), a.day(a.moment(-1, 0), false)),
            ("Tomorrow 09:00".into(), "Yesterday".into())
        );
        assert_eq!(
            (a.day(a.moment(3, 0), false), a.day(a.moment(-7, 0), false)),
            ("Fri 1 Jan 2027".into(), "Tue 22 Dec".into())
        );
    }

    #[test]
    fn every_page_draws_and_finds() {
        let mut a = Notes { now: 1_798_416_000, next: 10, ..Default::default() };
        a.view((312.0, 600.0));
        a.notes.push(note(vec![What::Words("Call the Baker".into()), What::Line("bread".into(), true)]));
        a.mend(7);
        for find in ["baker", "BREAD", "title"] {
            a.find = find.into();
            assert_eq!(a.found().len(), 1, "{find}");
        }
        a.find = "nothing".into();
        assert!(a.found().is_empty());
        a.find.clear();
        assert_eq!((a.notes[0].ticked(), a.notes[0].says()), ((1, 1), "Call the Baker · bread".into()));
        for over in [
            None,
            Some(Over::Lock(7)),
            Some(Over::About(7)),
            Some(Over::Folder(7, "a".into())),
            Some(Over::Remind(7, 1, vec![9, 9, 9, 9])),
        ] {
            a.over = over;
            for open in [None, Some(7)] {
                a.open = open;
                a.view((312.0, 600.0));
            }
        }
    }

    #[test]
    fn the_largest_note_there_can_be_is_read_back_whole() {
        let mut n = note(vec![What::Words(String::new())]);
        // Line ends: each is two letters in the file.
        while n.pieces.len() < MOST_PIECES && n.room(WORDS as usize) {
            n.pieces.insert(0, Piece { id: 0, what: What::Words("\n".repeat(WORDS as usize)) });
        }
        let file = n.file();
        assert!(n.pieces.len() > 10 && file.len() <= FILE, "{} {}", n.pieces.len(), file.len());
        assert_eq!(
            Note::read(7, &file).unwrap().words().map(str::len).sum::<usize>(),
            (n.pieces.len() - 1) * WORDS as usize
        );
    }
}
