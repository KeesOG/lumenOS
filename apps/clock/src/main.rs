//! Clock (D153, D154): alarms, bedtime, the time in other cities, timers and a stopwatch. The app only says when to
//! ring: the system keeps the time and rings, with the app closed too.

use lumenapp::kit::*;
use lumenapp::place::{City, cities};
use lumenapp::{Align, Card, Count, Event, Radius, Role, TextRole, When};
use std::io;

const DAY: i64 = 86_400;
const ALL_DAYS: u8 = 0x7f;
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const TABS: [&str; 4] = ["Alarms", "World", "Timers", "Stopwatch"];
/// The system rings for at most 32 a app: alarms, timers and bedtime's two together.
const MOST_ALARMS: usize = 24;
const MOST_TIMERS: usize = 6;
const MOST_CITIES: usize = 12;
const MOST_LAPS: usize = 99;
/// The app's numbers for its alarms: alarm `n` is `n`; timer `n` is this and `n`; bedtime has two.
const TIMER: u32 = 1000;
const WAKE: u32 = 2000;
const BED: u32 = 2001;
/// Things that open into pages ([`View::morph`]).
const NEW: u64 = 1;
const SLEEP: u64 = 2;
const ADD_CITY: u64 = 3;
const ROW: u64 = 100;

#[derive(Clone, Debug, PartialEq)]
struct Alarm {
    id: u32,
    minute: u16,
    /// Bit 0 Monday; none: once, the next time it is that time.
    days: u8,
    on: bool,
    /// When a one-time alarm rings (seconds since 1970).
    at: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct Timer {
    id: u32,
    seconds: u32,
    /// When it is over; paused: how much is left.
    end: u64,
    paused: Option<u32>,
}

/// When to wake and how long to sleep.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bedtime {
    on: bool,
    wake: u16,
    /// Minutes of sleep.
    sleep: u16,
    days: u8,
}

/// The time an alarm (or bedtime) is being set to: digits as typed, and its days.
#[derive(Clone, Debug, Default, PartialEq)]
struct Edit {
    /// None: a new one.
    id: Option<u32>,
    digits: Vec<u8>,
    days: u8,
}

#[derive(Clone, Debug, PartialEq)]
enum Page {
    Alarm(Edit),
    Sleep(Edit),
    /// Adding a city: its first letter, once chosen.
    City(Option<char>),
}

struct Clock {
    /// Milliseconds since 1970, and the owner's zone, as last heard.
    now: u64,
    east: i32,
    tab: usize,
    page: Option<Page>,
    alarms: Vec<Alarm>,
    bed: Bedtime,
    cities: Vec<City>,
    timers: Vec<Timer>,
    /// The digits typed for a new timer.
    typed: Vec<u8>,
    /// The stopwatch: what it had when last stopped (ms), since when it runs, and the laps' ends.
    watch: u64,
    running: Option<u64>,
    laps: Vec<u64>,
    /// The owner said no to alarms.
    silent: bool,
}

#[derive(Clone, Debug)]
enum Msg {
    Tab(usize),
    Close,
    New,
    Open(u32),
    Switch(u32),
    Key(Pad),
    Day(u8),
    Save,
    Remove,
    Sleep,
    SleepSwitch,
    /// This many minutes of sleep more or less.
    SleepLength(i16),
    AddCity,
    Letter(char),
    City(usize),
    RemoveCity(usize),
    Quick(u32),
    StartTimer,
    Pause(u32),
    RemoveTimer(u32),
    Watch,
    Lap,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock {
            now: 0,
            east: 0,
            tab: 0,
            page: None,
            alarms: vec![],
            bed: Bedtime { on: false, wake: 7 * 60, sleep: 8 * 60, days: ALL_DAYS },
            cities: vec![],
            timers: vec![],
            typed: vec![],
            watch: 0,
            running: None,
            laps: vec![],
            silent: false,
        }
    }
}

fn hm(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60 % 24, minute % 60)
}

/// `s` seconds, as a countdown shows them.
fn long(s: u64) -> String {
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

fn exact(ms: u64) -> String {
    format!("{}.{}", long(ms / 1000), ms / 100 % 10)
}

/// Which days, in words.
fn days(d: u8) -> String {
    match d & ALL_DAYS {
        0 => "Once".into(),
        ALL_DAYS => "Every day".into(),
        0b001_1111 => "Weekdays".into(),
        0b110_0000 => "Weekends".into(),
        d => {
            let on = DAYS.iter().enumerate().filter(|(i, _)| d & (1 << i) != 0);
            on.map(|(_, n)| *n).collect::<Vec<_>>().join(", ")
        }
    }
}

/// The minute of the day four digits mean, if there is one: 07 30, not 27 80.
fn typed_minute(d: &[u8]) -> Option<u16> {
    let [a, b, c, e] = *d else { return None };
    let (h, m) = (u16::from(a) * 10 + u16::from(b), u16::from(c) * 10 + u16::from(e));
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn digits_of(minute: u16) -> Vec<u8> {
    let (h, m) = (minute / 60 % 24, minute % 60);
    [h / 10, h % 10, m / 10, m % 10].iter().map(|d| *d as u8).collect()
}

/// The seconds the digits of a timer mean, read from the right: 130 is 1:30.
fn typed_seconds(d: &[u8]) -> u32 {
    let n = d.iter().fold(0u32, |n, d| n * 10 + u32::from(*d));
    n / 10_000 * 3600 + n / 100 % 100 * 60 + n % 100
}

/// The next moment after `now` (seconds) the clock `east` of UTC shows `minute`.
fn next(minute: u16, now: u64, east: i32) -> u64 {
    let local = now as i64 + i64::from(east);
    let today = local.div_euclid(DAY) * DAY + i64::from(minute) * 60;
    let t = if today > local { today } else { today + DAY };
    u64::try_from(t - i64::from(east)).unwrap_or(0)
}

impl Bedtime {
    /// When to go to bed, and on which days: the evening before, when that is past midnight's other side.
    fn bed(&self) -> (u16, u8) {
        let minute = (self.wake + 1440 - self.sleep) % 1440;
        let d = self.days & ALL_DAYS;
        let before = (d >> 1) | ((d & 1) << 6);
        (minute, if minute > self.wake { before } else { d })
    }
}

impl Clock {
    fn secs(&self) -> u64 {
        self.now / 1000
    }

    fn look(&mut self) {
        let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        self.now = u64::try_from(d.as_millis()).unwrap_or(0);
        let now = self.secs();
        // A one-time alarm that rang is off; a timer that is over goes.
        for a in self.alarms.iter_mut().filter(|a| a.days == 0 && a.at <= now) {
            a.on = false;
        }
        self.timers.retain(|t| t.paused.is_some() || t.end > now);
    }

    /// Tells the system about an alarm as it is now.
    fn ring(&mut self, id: u32, sys: &mut Sys) -> io::Result<()> {
        let (now, east) = (self.secs(), self.east);
        let Some(a) = self.alarms.iter_mut().find(|a| a.id == id) else { return sys.alarm(id, "", None) };
        if a.days == 0 {
            a.at = next(a.minute, now, east);
        }
        let when = if a.days == 0 { When::At(a.at) } else { When::Days { minute: a.minute, days: a.days } };
        sys.alarm(id, "Alarm", a.on.then_some(when))
    }

    fn ring_bed(&self, sys: &mut Sys) -> io::Result<()> {
        let b = &self.bed;
        let (minute, days) = b.bed();
        let on = b.on && b.days != 0;
        sys.alarm(WAKE, "Good morning", on.then_some(When::Days { minute: b.wake, days: b.days }))?;
        sys.remind(BED, "Time for bed", on.then_some(When::Days { minute, days }))
    }

    fn ring_timer(&self, id: u32, sys: &mut Sys) -> io::Result<()> {
        let t = self.timers.iter().find(|t| t.id == id && t.paused.is_none());
        let title = t.map_or(String::new(), |t| format!("{} timer", long(t.seconds.into())));
        sys.alarm(TIMER + id, &title, t.map(|t| When::At(t.end)))?;
        // The home shows the timer that is over first.
        let first = self.timers.iter().filter(|t| t.paused.is_none()).min_by_key(|t| t.end);
        let card = first.map(|t| (format!("{} timer", long(t.seconds.into())), t.end));
        let card = card.as_ref().map(|(title, end)| Card {
            title,
            text: "Rings when it is over",
            until: *end,
            count: Count::Down(*end),
            progress: None,
        });
        sys.card(card.as_ref())
    }

    /// Ticks as often as what is seen changes: the stopwatch ten times a second, the rest once.
    fn pace(&self, sys: &mut Sys) -> io::Result<()> {
        sys.tick(if self.tab == 3 && self.running.is_some() { 100 } else { 1000 })
    }

    fn elapsed(&self) -> u64 {
        self.watch + self.running.map_or(0, |s| self.now.saturating_sub(s))
    }

    fn free(used: impl Fn(u32) -> bool) -> u32 {
        (1..).find(|n| !used(*n)).unwrap_or(0)
    }

    fn edit(&mut self) -> Option<&mut Edit> {
        match &mut self.page {
            Some(Page::Alarm(e) | Page::Sleep(e)) => Some(e),
            _ => None,
        }
    }

    fn start(&mut self, seconds: u32, sys: &mut Sys) -> io::Result<()> {
        if seconds == 0 || self.timers.len() >= MOST_TIMERS {
            return Ok(());
        }
        let id = Clock::free(|n| self.timers.iter().any(|t| t.id == n));
        self.timers.push(Timer { id, seconds, end: self.secs() + u64::from(seconds), paused: None });
        self.typed.clear();
        self.ring_timer(id, sys)
    }

    // ---- views ----

    fn note(words: impl Into<String>) -> View<Msg> {
        text(words).style(TextRole::Label).color(Role::OnSurfaceDim)
    }

    /// A slab of the list: words on the left, something on the right.
    fn slab(big: String, small: String, on: bool, side: View<Msg>) -> View<Msg> {
        let ink = if on { Role::OnSurface } else { Role::OnSurfaceDim };
        let words = column(vec![text(big).text_size(32.0).bold().color(ink), Clock::note(small)]).spacing(2.0);
        let r = row(vec![words.width(Size::Grow(1.0)), side]).cross(Cross::Center).spacing(8.0);
        r.padding_each(18.0, 12.0, 12.0, 12.0).fill(Role::Surface, Radius::L)
    }

    /// "in 7 h 20 min", for the alarm that rings next.
    fn soon(&self) -> Option<String> {
        let now = self.secs();
        let local = now as i64 + i64::from(self.east);
        let today = local.div_euclid(DAY);
        let of = |minute: u16, days: u8| {
            (0..=7).find_map(|n| {
                let weekday = (today + n + 3).rem_euclid(7);
                let t = (today + n) * DAY + i64::from(minute) * 60;
                (days & (1 << weekday) != 0 && t > local).then_some((t - local) as u64)
            })
        };
        let own = self.alarms.iter().filter(|a| a.on).filter_map(|a| match a.days {
            0 => a.at.checked_sub(now),
            d => of(a.minute, d),
        });
        let bed = self.bed.on.then(|| of(self.bed.wake, self.bed.days)).flatten();
        let m = own.chain(bed).min()?.div_ceil(60);
        Some(match (m / 1440, m / 60 % 24, m % 60) {
            (0, 0, m) => format!("Next one in {m} min"),
            (0, h, m) => format!("Next one in {h} h {m} min"),
            (d, h, _) => format!("Next one in {d} d {h} h"),
        })
    }

    fn alarms_tab(&self) -> Vec<View<Msg>> {
        let mut all = vec![];
        if self.silent {
            all.push(
                Clock::note("Alarms are off for Clock: allow them in Settings > Apps > Clock.").color(Role::Danger),
            );
        } else if let Some(s) = self.soon() {
            all.push(Clock::note(s));
        }
        let b = &self.bed;
        let when = if b.on { days(b.days) } else { "off".into() };
        let sleep = format!("Bedtime {} · {when}", hm(b.bed().0));
        let bed = Clock::slab(hm(b.wake), sleep, b.on, switch(b.on, Msg::SleepSwitch));
        all.push(bed.key(SLEEP).morph(SLEEP).on_tap(Msg::Sleep));
        let mut list: Vec<&Alarm> = self.alarms.iter().collect();
        list.sort_by_key(|a| (a.minute, a.id));
        for a in list {
            let v = Clock::slab(hm(a.minute), days(a.days), a.on, switch(a.on, Msg::Switch(a.id)));
            let k = ROW + u64::from(a.id);
            all.push(v.key(k).morph(k).on_tap(Msg::Open(a.id)));
        }
        if self.alarms.len() < MOST_ALARMS {
            all.push(main_button("New alarm", Msg::New).key(NEW).morph(NEW));
        }
        all
    }

    fn world_tab(&self) -> Vec<View<Msg>> {
        let now = self.secs() as i64;
        let here = now + i64::from(self.east);
        let minute = |t: i64| hm((t.rem_euclid(DAY) / 60) as u16);
        let mut all = vec![Clock::slab(minute(here), "Here".into(), true, spacer().width(Size::Fixed(0.0)))];
        for (i, c) in self.cities.iter().enumerate() {
            let there = now + i64::from(c.offset(now));
            let day = match there.div_euclid(DAY) - here.div_euclid(DAY) {
                0 => "",
                1.. => "tomorrow, ",
                _ => "yesterday, ",
            };
            let (h, m) = ((there - here).abs() / 3600, (there - here).abs() / 60 % 60);
            let far = match (h, m) {
                (0, 0) => "same time".to_string(),
                (h, m) => {
                    let more = if m > 0 { format!(" {m} min") } else { String::new() };
                    format!("{h} h{more} {}", if there > here { "ahead" } else { "behind" })
                }
            };
            let remove = text("Remove").text_size(15.0).color(Role::OnSurfaceDim).align(Align::Center);
            let remove = column(vec![remove]).main(Main::Center).size(80.0, 56.0).on_tap(Msg::RemoveCity(i));
            all.push(Clock::slab(minute(there), format!("{} · {day}{far}", c.name), true, remove));
        }
        if self.cities.len() < MOST_CITIES {
            all.push(main_button("Add a city", Msg::AddCity).key(ADD_CITY).morph(ADD_CITY));
        }
        all
    }

    fn timers_tab(&self) -> Vec<View<Msg>> {
        let mut all = vec![];
        for t in &self.timers {
            let left = t.paused.map_or_else(|| t.end.saturating_sub(self.secs()), u64::from);
            let state = if t.paused.is_some() { " · paused" } else { "" };
            let side = |words: &str, m: Msg| {
                let w = text(words).text_size(15.0).bold().align(Align::Center);
                column(vec![w]).main(Main::Center).size(76.0, 56.0).fill(Role::Veil, Radius::Full).on_tap(m)
            };
            let go = side(if t.paused.is_some() { "Go on" } else { "Pause" }, Msg::Pause(t.id));
            let both = row(vec![go, side("Cancel", Msg::RemoveTimer(t.id))]).spacing(8.0);
            let small = format!("{} timer{state}", long(t.seconds.into()));
            all.push(Clock::slab(long(left), small, t.paused.is_none(), both).key(ROW + u64::from(t.id)));
        }
        if self.timers.len() >= MOST_TIMERS {
            return all;
        }
        let s = typed_seconds(&self.typed);
        let ink = if s == 0 { Role::OnSurfaceFaint } else { Role::OnSurface };
        let shown = self.typed.iter().fold(0u32, |n, d| n * 10 + u32::from(*d));
        let shown = format!("{:02}:{:02}:{:02}", shown / 10_000, shown / 100 % 100, shown % 100);
        all.push(text(shown).text_size(48.0).bold().color(ink).align(Align::Center));
        let quick = [(60, "1 min"), (300, "5 min"), (600, "10 min"), (1800, "30 min")];
        let quick = quick.iter().map(|(s, name)| {
            let word = text(*name).style(TextRole::Body).align(Align::Center);
            let v = column(vec![word]).main(Main::Center).cross(Cross::Stretch).grow(1.0);
            v.fill(Role::Veil, Radius::Full).on_tap(Msg::Quick(*s))
        });
        all.push(row(quick.collect()).cross(Cross::Stretch).height(Size::Fixed(48.0)).spacing(8.0));
        all.push(pad("", Msg::Key));
        all.push(main_button("Start", Msg::StartTimer).disabled(s == 0));
        all
    }

    fn watch_tab(&self) -> Vec<View<Msg>> {
        let t = self.elapsed();
        let mut all = vec![
            column(vec![text(exact(t)).text_size(64.0).bold().align(Align::Center)]).padding_each(0.0, 36.0, 0.0, 36.0),
        ];
        let second = if self.running.is_some() { "Lap" } else { "Clear" };
        let share = Size::Grow(1.0);
        all.push(
            row(vec![
                button(second, Msg::Lap).disabled(t == 0).width(share),
                main_button(if self.running.is_some() { "Stop" } else { "Start" }, Msg::Watch).width(share),
            ])
            .spacing(12.0),
        );
        let before = |i: usize| i.checked_sub(1).and_then(|i| self.laps.get(i)).copied().unwrap_or(0);
        for (i, end) in self.laps.iter().enumerate().rev() {
            let r = row(vec![
                text(format!("Lap {}", i + 1)).color(Role::OnSurfaceDim).width(Size::Grow(1.0)),
                text(exact(end.saturating_sub(before(i)))).bold(),
            ]);
            all.push(r.padding_each(18.0, 12.0, 18.0, 12.0).fill(Role::Surface, Radius::M).key(ROW + i as u64));
        }
        all
    }

    /// The time being typed, the days, and the pad.
    fn time_page(&self, e: &Edit, title: &str, more: Vec<View<Msg>>) -> Vec<View<Msg>> {
        let digit = |i: usize| e.digits.get(i).copied().unwrap_or(0);
        let shown = format!("{}{}:{}{}", digit(0), digit(1), digit(2), digit(3));
        let wrong = e.digits.len() == 4 && typed_minute(&e.digits).is_none();
        let ink = match e.digits.len() {
            _ if wrong => Role::Danger,
            4 => Role::OnSurface,
            _ => Role::OnSurfaceFaint,
        };
        let day = |(i, name): (usize, &&str)| {
            let on = e.days & (1 << i) != 0;
            let word = text(&name[..1]).style(TextRole::Subheading).align(Align::Center);
            let word = word.color(if on { Role::OnAccent } else { Role::OnSurfaceDim });
            let v = column(vec![word]).main(Main::Center).cross(Cross::Stretch).grow(1.0).on_tap(Msg::Day(i as u8));
            v.fill(if on { Role::Accent } else { Role::Veil }, Radius::Full)
        };
        let week = row(DAYS.iter().enumerate().map(day).collect()).cross(Cross::Stretch).height(Size::Fixed(48.0));
        let mut all = vec![
            text(title).style(TextRole::Heading),
            text(shown).text_size(64.0).bold().color(ink).align(Align::Center),
            week.spacing(6.0),
            Clock::note(days(e.days)).align(Align::Center),
        ];
        all.extend(more);
        all.push(spacer());
        all.push(pad("", Msg::Key));
        let share = Size::Grow(1.0);
        let ok = typed_minute(&e.digits).is_some();
        let save = main_button("Save", Msg::Save).disabled(!ok).width(share);
        all.push(row(vec![button("Cancel", Msg::Close).width(share), save]).spacing(12.0));
        all
    }

    fn sleep_length(&self) -> View<Msg> {
        let b = &self.bed;
        let step = |words: &str, by: i16| {
            let w = text(words).text_size(24.0).bold().align(Align::Center);
            column(vec![w])
                .main(Main::Center)
                .size(56.0, 56.0)
                .fill(Role::Veil, Radius::Full)
                .on_tap(Msg::SleepLength(by))
        };
        let half = if b.sleep % 60 == 0 { "" } else { " 30 min" };
        let words = column(vec![
            text(format!("{} h{half} of sleep", b.sleep / 60)).style(TextRole::Subheading).align(Align::Center),
            Clock::note("A quiet reminder comes at bedtime").align(Align::Center),
        ]);
        row(vec![step("−", -30), words.grow(1.0), step("+", 30)]).cross(Cross::Center).spacing(8.0)
    }

    fn city_page(&self, letter: Option<char>) -> Vec<View<Msg>> {
        let mut all = vec![text("Add a city").style(TextRole::Heading)];
        match letter {
            None => {
                all.push(Clock::note("Its first letter"));
                let letters: Vec<char> = ('A'..='Z').collect();
                for line in letters.chunks(5) {
                    let mut keys: Vec<View<Msg>> = line
                        .iter()
                        .map(|c| {
                            let v = column(vec![text(c.to_string()).text_size(22.0).align(Align::Center)]).grow(1.0);
                            let v = v.main(Main::Center).cross(Cross::Stretch);
                            let any = cities().any(|x| x.name.starts_with(*c));
                            v.fill(Role::Veil, Radius::M).disabled(!any).on_tap(Msg::Letter(*c))
                        })
                        .collect();
                    keys.resize_with(5, spacer);
                    all.push(row(keys).cross(Cross::Stretch).height(Size::Fixed(56.0)).spacing(8.0));
                }
                all.push(spacer());
            }
            Some(l) => {
                let found = cities().enumerate().filter(|(_, c)| c.name.starts_with(l));
                let rows = found.map(|(i, c)| {
                    let words = column(vec![text(c.name).style(TextRole::Subheading), Clock::note(c.country)]);
                    words.padding_each(18.0, 10.0, 18.0, 10.0).fill(Role::Veil, Radius::M).on_tap(Msg::City(i))
                });
                all.push(column(rows.collect()).spacing(8.0).scroll().grow(1.0));
            }
        }
        all.push(button("Cancel", Msg::Close));
        all
    }

    /// What is kept: a line each, read back by [`Clock::read`].
    fn lines(&self) -> String {
        let b = &self.bed;
        let mut s = format!("tab {}\nbed {} {} {} {}\n", self.tab, u8::from(b.on), b.wake, b.sleep, b.days);
        for a in &self.alarms {
            s += &format!("alarm {} {} {} {} {}\n", a.id, a.minute, a.days, u8::from(a.on), a.at);
        }
        for t in &self.timers {
            s += &format!("timer {} {} {} {}\n", t.id, t.seconds, t.end, t.paused.map_or(0, |p| p + 1));
        }
        for c in &self.cities {
            s += &format!("city {}", c.saved());
        }
        s += &format!("watch {} {}\n", self.watch, self.running.unwrap_or(0));
        for l in &self.laps {
            s += &format!("lap {l}\n");
        }
        s
    }

    fn read(&mut self, line: &str) -> Option<()> {
        let (what, rest) = line.split_once(' ')?;
        if what == "city" {
            let c = City::from_saved(rest)?;
            if self.cities.len() < MOST_CITIES {
                self.cities.push(c);
            }
            return Some(());
        }
        let n: Vec<u64> = rest.split(' ').map_while(|x| x.parse().ok()).collect();
        let small = |v: u64, most: u16| u16::try_from(v).ok().filter(|v| *v < most);
        match (what, n.as_slice()) {
            ("tab", [t]) => self.tab = usize::try_from(*t).ok().filter(|t| *t < TABS.len())?,
            ("bed", [on, wake, sleep, days]) => {
                let sleep = small(*sleep, 721).filter(|s| *s >= 240)?;
                self.bed = Bedtime { on: *on == 1, wake: small(*wake, 1440)?, sleep, days: small(*days, 128)? as u8 };
            }
            ("alarm", [id, minute, days, on, at]) if self.alarms.len() < MOST_ALARMS => {
                let id = small(*id, TIMER as u16)?.into();
                let (minute, days) = (small(*minute, 1440)?, small(*days, 128)? as u8);
                self.alarms.push(Alarm { id, minute, days, on: *on == 1, at: *at });
            }
            ("timer", [id, seconds, end, paused]) if self.timers.len() < MOST_TIMERS => {
                let paused = paused.checked_sub(1).and_then(|p| u32::try_from(p).ok());
                let id = small(*id, TIMER as u16)?.into();
                self.timers.push(Timer { id, seconds: u32::try_from(*seconds).ok()?, end: *end, paused });
            }
            ("watch", [had, since]) => (self.watch, self.running) = (*had, Some(*since).filter(|s| *s > 0)),
            ("lap", [t]) if self.laps.len() < MOST_LAPS => self.laps.push(*t),
            _ => {}
        }
        Some(())
    }
}

impl App for Clock {
    type Msg = Msg;

    fn view(&self, _room: (f32, f32)) -> View<Msg> {
        let list = match self.tab {
            0 => self.alarms_tab(),
            1 => self.world_tab(),
            2 => self.timers_tab(),
            _ => self.watch_tab(),
        };
        let under = titled(TABS.get(self.tab).unwrap_or(&"Clock"), vec![], list, Some(tabs(&TABS, self.tab, Msg::Tab)));
        let mut open = vec![under];
        if let Some(p) = &self.page {
            let (parts, thing) = match p {
                Page::Alarm(e) => {
                    let title = if e.id.is_some() { "Change alarm" } else { "New alarm" };
                    let gone = e.id.map(|_| button("Remove alarm", Msg::Remove));
                    (self.time_page(e, title, gone.into_iter().collect()), e.id.map_or(NEW, |i| ROW + u64::from(i)))
                }
                Page::Sleep(e) => (self.time_page(e, "Wake up at", vec![self.sleep_length()]), SLEEP),
                Page::City(l) => (self.city_page(*l), ADD_CITY),
            };
            let page = column(parts).spacing(12.0).padding(16.0).grow(1.0);
            open.push(page.fill(Role::Bar, Radius::Xl).morph(thing));
        }
        pages(open)
    }

    fn update(&mut self, m: Msg, sys: &mut Sys) -> io::Result<()> {
        self.look();
        match m {
            Msg::Tab(t) => {
                self.tab = t;
                self.pace(sys)?;
            }
            Msg::Close => self.page = None,
            Msg::New => self.page = Some(Page::Alarm(Edit::default())),
            Msg::Open(id) => {
                let a = self.alarms.iter().find(|a| a.id == id);
                self.page = a.map(|a| Page::Alarm(Edit { id: Some(id), digits: digits_of(a.minute), days: a.days }));
            }
            Msg::Switch(id) => {
                if let Some(a) = self.alarms.iter_mut().find(|a| a.id == id) {
                    a.on = !a.on;
                }
                self.ring(id, sys)?;
            }
            Msg::Key(k) => {
                let (digits, most) = match self.edit() {
                    Some(e) => (&mut e.digits, 4),
                    None => (&mut self.typed, 6),
                };
                match k {
                    // A whole time is there already: typing starts another.
                    Pad::Digit(d) if most == 4 && digits.len() >= 4 => *digits = vec![d],
                    Pad::Digit(d) if digits.len() < most && (most == 4 || d > 0 || !digits.is_empty()) => {
                        digits.push(d)
                    }
                    Pad::Delete => drop(digits.pop()),
                    _ => {}
                }
            }
            Msg::Day(d) => {
                if let Some(e) = self.edit() {
                    e.days ^= 1 << (d % 7);
                }
            }
            Msg::Save => match self.page.take() {
                Some(Page::Alarm(e)) => {
                    let Some(minute) = typed_minute(&e.digits) else { return Ok(()) };
                    let id = e.id.unwrap_or_else(|| Clock::free(|n| self.alarms.iter().any(|a| a.id == n)));
                    self.alarms.retain(|a| a.id != id);
                    self.alarms.push(Alarm { id, minute, days: e.days, on: true, at: 0 });
                    self.ring(id, sys)?;
                }
                Some(Page::Sleep(e)) => {
                    let Some(wake) = typed_minute(&e.digits) else { return Ok(()) };
                    self.bed = Bedtime { on: e.days != 0, wake, days: e.days, ..self.bed };
                    self.ring_bed(sys)?;
                }
                _ => {}
            },
            Msg::Remove => {
                if let Some(id) = self.edit().and_then(|e| e.id) {
                    self.alarms.retain(|a| a.id != id);
                    self.page = None;
                    self.ring(id, sys)?;
                }
            }
            Msg::Sleep => {
                let e = Edit { id: None, digits: digits_of(self.bed.wake), days: self.bed.days };
                self.page = Some(Page::Sleep(e));
            }
            Msg::SleepSwitch => {
                self.bed.on = !self.bed.on;
                self.ring_bed(sys)?;
            }
            Msg::SleepLength(by) => {
                self.bed.sleep = self.bed.sleep.saturating_add_signed(by).clamp(4 * 60, 12 * 60);
                if self.bed.on {
                    self.ring_bed(sys)?;
                }
            }
            Msg::AddCity => self.page = Some(Page::City(None)),
            Msg::Letter(l) => self.page = Some(Page::City(Some(l))),
            Msg::City(i) => {
                if let Some(c) = cities().nth(i).filter(|c| !self.cities.contains(c)) {
                    self.cities.push(c);
                }
                self.page = None;
            }
            Msg::RemoveCity(i) => {
                if i < self.cities.len() {
                    self.cities.remove(i);
                }
            }
            Msg::Quick(s) => self.start(s, sys)?,
            Msg::StartTimer => self.start(typed_seconds(&self.typed), sys)?,
            Msg::Pause(id) => {
                let now = self.secs();
                if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
                    match t.paused.take() {
                        Some(left) => t.end = now + u64::from(left),
                        None => t.paused = Some(u32::try_from(t.end.saturating_sub(now)).unwrap_or(0)),
                    }
                }
                self.ring_timer(id, sys)?;
            }
            Msg::RemoveTimer(id) => {
                self.timers.retain(|t| t.id != id);
                self.ring_timer(id, sys)?;
            }
            Msg::Watch => {
                match self.running.take() {
                    Some(s) => self.watch += self.now.saturating_sub(s),
                    None => self.running = Some(self.now),
                }
                self.pace(sys)?;
            }
            Msg::Lap if self.running.is_some() => {
                if self.laps.len() < MOST_LAPS {
                    self.laps.push(self.elapsed());
                }
            }
            Msg::Lap => (self.watch, self.laps) = (0, vec![]),
        }
        Ok(())
    }

    fn event(&mut self, e: Event, sys: &mut Sys) -> io::Result<()> {
        self.look();
        match e {
            Event::Alarms(yes) => self.silent = !yes,
            Event::Zone => {
                self.east = sys.zone();
                // A one-time alarm is a time on the clock too: another moment now.
                let once: Vec<u32> = self.alarms.iter().filter(|a| a.on && a.days == 0).map(|a| a.id).collect();
                for id in once {
                    self.ring(id, sys)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn start(&mut self, sys: &mut Sys) -> io::Result<()> {
        self.east = sys.zone();
        self.look();
        self.pace(sys)
    }

    fn save(&self) -> Option<Vec<u8>> {
        Some(self.lines().into_bytes())
    }

    fn restore(&mut self, saved: &[u8]) {
        for l in String::from_utf8_lossy(saved).lines() {
            let _ = self.read(l);
        }
    }
}

pub fn main() {
    lumenapp::kit::main("clock", Clock::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_times() {
        assert_eq!(typed_minute(&[0, 7, 3, 0]), Some(450));
        assert_eq!((typed_minute(&[2, 4, 0, 0]), typed_minute(&[0, 7, 6, 0]), typed_minute(&[7])), (None, None, None));
        assert_eq!(typed_minute(&digits_of(1439)), Some(1439));
        assert_eq!((typed_seconds(&[1, 3, 0]), typed_seconds(&[1, 0, 0, 0, 0]), typed_seconds(&[])), (90, 3600, 0));
        assert_eq!((long(59), long(3661), exact(61_250)), ("0:59".into(), "1:01:01".into(), "1:01.2".into()));
    }

    #[test]
    fn a_one_time_alarm_is_the_next_time_the_clock_shows_it() {
        // 1970-01-02 12:00 UTC, an hour east: 13:00.
        let now = 86_400 + 12 * 3600;
        assert_eq!(next(13 * 60 + 1, now, 3600), now + 60);
        assert_eq!(next(13 * 60, now, 3600), now + 86_400);
        assert_eq!(next(0, now, -3600), now + 13 * 3600);
    }

    #[test]
    fn bedtime_is_the_evening_before() {
        let b = Bedtime { on: true, wake: 420, sleep: 480, days: 0b1 };
        assert_eq!(b.bed(), (23 * 60, 0b100_0000), "for Monday morning: Sunday evening");
        assert_eq!(Bedtime { wake: 600, ..b }.bed(), (120, 0b1), "past midnight: the same day");
    }

    #[test]
    fn what_is_kept_comes_back_and_broken_lines_do_not() {
        let mut c = Clock { tab: 2, watch: 5000, running: Some(7), laps: vec![100, 200], ..Default::default() };
        c.alarms.push(Alarm { id: 1, minute: 450, days: 3, on: true, at: 9 });
        c.timers.push(Timer { id: 1, seconds: 60, end: 99, paused: Some(0) });
        c.cities.extend(cities().take(2));
        let mut back = Clock::default();
        back.restore(&c.save().unwrap());
        assert_eq!(back.lines(), c.lines());
        assert_eq!(back.cities, c.cities);
        let mut bad = Clock::default();
        bad.restore(b"tab 9\nbed 1 9999 1 1\nalarm 1 1440 0 1 0\ntimer 1\ncity Nowhere\n\xff\nlap x\nwatch 1");
        assert_eq!(bad.lines(), Clock::default().lines());
    }

    #[test]
    fn every_page_draws() {
        let mut c = Clock { now: 1_798_416_000_000, ..Default::default() };
        c.alarms.push(Alarm { id: 1, minute: 450, days: 0, on: true, at: 1_798_416_100 });
        c.cities.extend(cities().take(1));
        let edit = Edit { id: Some(1), digits: vec![2, 7], days: 5 };
        let all = [None, Some(Page::Alarm(edit.clone())), Some(Page::Sleep(edit)), Some(Page::City(Some('A')))];
        for page in all {
            c.page = page;
            for tab in 0..4 {
                c.tab = tab;
                c.view((312.0, 600.0));
            }
        }
        assert_eq!(c.soon().as_deref(), Some("Next one in 2 min"));
    }
}
