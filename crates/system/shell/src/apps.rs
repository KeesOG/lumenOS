//! Settings' Apps page (D152): every installed app with what it holds, and what apps did in the background, hour by
//! hour. One app's page is made the same way: the same two tabs at the same place, the same chart, the same period, for
//! that app alone. appd does the measuring ([`appproto::usage`]); this shows it in the owner's time.

use crate::home::{Home, Kind, Msg, Tile};
use crate::system::Page;
use appproto::usage::Use;
use style::{Radius, Role, Space, TextRole};
use ui::{Cross, Drag, Main, Phase, Size, View, column, row, spacer, text};

/// What appd says of one installed app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppUse {
    pub id: String,
    pub version: u64,
    pub run: Run,
    /// Bytes of memory it holds now.
    pub memory: u64,
    /// Bytes of storage: the app, and what it keeps (at least: `more`).
    pub app: u64,
    pub data: u64,
    pub more: bool,
    pub hours: Vec<(u32, Use)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Run {
    #[default]
    No,
    Seen,
    Hidden,
    Frozen,
}

impl From<appproto::appd::Use> for AppUse {
    fn from(u: appproto::appd::Use) -> AppUse {
        let run = match u.run {
            1 => Run::Seen,
            2 => Run::Hidden,
            3 => Run::Frozen,
            _ => Run::No,
        };
        AppUse {
            id: u.id,
            version: u.version,
            run,
            memory: u.memory,
            app: u.app,
            data: u.data,
            more: u.more,
            hours: appproto::usage::hours(&u.hours),
        }
    }
}

/// What the owner asks of these pages.
#[derive(Clone, Debug, PartialEq)]
pub enum Tap {
    /// Activity, or the other tab.
    Activity(bool),
    /// An app's page.
    App(String),
    /// Seven days, or 24 hours.
    Week(bool),
    /// Time on the screen, or in the background.
    Seen(bool),
    /// A bar of the chart.
    Bar(usize),
    /// A finger that went down on this bar slides along the chart.
    Slide(usize, Drag),
    Open(String),
    Stop(String),
    /// Remove: asked, thought better of, sure.
    Remove(bool),
    RemoveSure(String),
}

/// How the pages are looked at: kept from page to page, so an app opened from a day's activity shows that day.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub activity: bool,
    pub week: bool,
    pub seen: bool,
    pub bar: Option<usize>,
    pub removing: bool,
}

/// What the main loop asks appd for these pages.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Usage,
    Remove(String),
}

/// Keys of these pages' views: an app's rows count from [`ROWS`], a chart's bars from [`BARS`].
pub const APPS: u64 = 6000;
pub const BARS: u64 = 6050;
pub const ROWS: u64 = 6100;
/// The chart's height in units, and the room on both sides of its bars (the page's and the pane's).
const CHART: f32 = 104.0;
const SIDES: f32 = 2.0 * (18.0 + 18.0);

/// A chart's bars: what each covers, and what was used in it.
struct Bars {
    all: Vec<(Span, Use)>,
}

/// One bar's hours (since 1970, UTC), last one included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span(u32, u32);

const HOURS: u32 = 24;
const DAYS: i64 = 7;

/// The bars of the last 24 hours, or of seven days by the owner's midnight. `east`: seconds the clock is ahead of UTC.
fn spans(now: i64, east: i32, week: bool) -> Vec<Span> {
    let hour = |s: i64| u32::try_from(s.div_euclid(3600)).unwrap_or(0);
    let this = hour(now);
    if !week {
        return (0..HOURS).rev().map(|n| this.saturating_sub(n)).map(|h| Span(h, h)).collect();
    }
    let today = now.saturating_add(i64::from(east)).div_euclid(86_400);
    // A day's first hour is the first that begins in it (in some places midnight is at half past, UTC).
    let first = |d: i64| hour((d * 86_400 - i64::from(east)).saturating_add(3599));
    (0..DAYS).rev().map(|n| today - n).map(|d| Span(first(d), first(d + 1).saturating_sub(1))).collect()
}

/// Every app's hours put in their bars, each looked at once.
fn bars<'a>(apps: impl Iterator<Item = &'a AppUse>, spans: &[Span]) -> Bars {
    let mut all: Vec<_> = spans.iter().map(|s| (*s, Use::default())).collect();
    for (h, u) in apps.flat_map(|a| &a.hours) {
        // The bars follow each other in time.
        if let Some((s, sum)) = all.get_mut(spans.partition_point(|s| s.1 < *h))
            && s.0 <= *h
        {
            sum.add(u);
        }
    }
    Bars { all }
}

/// What one app used in the bar picked, or in all of them.
fn in_all(a: &AppUse, spans: &[Span], pick: Option<usize>) -> Use {
    let mut sum = Use::default();
    let (Some(from), Some(to)) = (spans.get(pick.unwrap_or(0)), spans.get(pick.unwrap_or(spans.len().max(1) - 1)))
    else {
        return sum;
    };
    a.hours.iter().filter(|(h, _)| (from.0..=to.1).contains(h)).for_each(|(_, u)| sum.add(u));
    sum
}

impl Bars {
    /// What was used in bar `i`, or in all of them.
    fn sum(&self, i: Option<usize>) -> Use {
        let mut sum = Use::default();
        self.all.iter().enumerate().filter(|(n, _)| i.is_none_or(|i| i == *n)).for_each(|(_, b)| sum.add(&b.1));
        sum
    }
}

/// A time as it is said: `0.4 s`, `12 s`, `3 min`, `1 h 12 min`.
pub fn time(ms: u64) -> String {
    match ms {
        0 => "0 s".into(),
        1..100 => "under 0.1 s".into(),
        100..9_950 => format!("{:.1} s", ms as f64 / 1e3).replace(".0 s", " s"),
        9_950..60_000 => format!("{} s", (ms / 1000).max(10)),
        60_000..3_600_000 => format!("{} min", ms / 60_000),
        _ => match (ms / 3_600_000, ms / 60_000 % 60) {
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        },
    }
}

fn bytes(n: u64) -> String {
    match n {
        0..1_000_000 => format!("{} KB", n.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

/// The time (and the processor time) looked at.
fn part(u: &Use, seen: bool) -> (u64, u64) {
    if seen { (u.front, u.front_cpu) } else { (u.back, u.back_cpu) }
}

fn id_of(t: &Tile) -> Option<&str> {
    match &t.kind {
        Kind::Installed(id) => Some(id),
        _ => None,
    }
}

impl AppUse {
    fn state(&self) -> &'static str {
        match self.run {
            Run::No => "Not running",
            Run::Seen => "On the screen",
            Run::Hidden => "In the background",
            Run::Frozen => "Paused",
        }
    }
}

impl Home {
    fn app_tile(&self, id: &str) -> Option<usize> {
        self.tiles.iter().position(|t| id_of(t) == Some(id))
    }

    /// The Apps page, or an app's: whether one is open (what it shows is then worth asking anew).
    pub fn apps_open(&self) -> bool {
        self.lock.is_none() && self.settings.as_ref().is_some_and(|s| matches!(s.page, Page::Apps | Page::App(_)))
    }

    /// appd's answer: what every app holds and used, by name.
    pub fn took_usage(&mut self, r: Result<Vec<AppUse>, String>) {
        self.usage = Some(r.map(|mut all| {
            let name = |a: &AppUse| self.app_tile(&a.id).map(|t| self.tiles[t].name.to_lowercase());
            all.sort_by_cached_key(|a| (name(a), a.id.clone()));
            all
        }));
    }

    pub(crate) fn apps_tap(&mut self, tap: &Tap) {
        if !matches!(tap, Tap::Slide(..)) {
            self.taps += 1;
        }
        let bar = (self.width - SIDES) / if self.settings.as_ref().is_some_and(|s| s.apps.week) { 7.0 } else { 24.0 };
        let Some(s) = &mut self.settings else { return };
        let look = &mut s.apps;
        look.removing = *tap == Tap::Remove(true);
        match tap {
            Tap::Activity(on) => look.activity = *on,
            Tap::App(id) => s.page = Page::App(id.clone()),
            Tap::Week(on) => (look.week, look.bar) = (*on, None),
            Tap::Seen(on) => look.seen = *on,
            Tap::Bar(i) => look.bar = if look.bar == Some(*i) { None } else { Some(*i) },
            Tap::Slide(from, d) => {
                let last = if look.week { 6 } else { 23 };
                let to = (*from as f32 + d.dx / bar.max(1.0)).round().clamp(0.0, last as f32) as usize;
                if look.bar != Some(to) && d.phase != Phase::End {
                    look.bar = Some(to);
                    self.feel = Some(style::Motion::Effects);
                }
            }
            Tap::Open(id) => {
                if let Some(t) = self.app_tile(id) {
                    self.settings = None;
                    ui::App::update(self, Msg::Open(t));
                }
            }
            Tap::Stop(id) => {
                if let Some(t) = self.app_tile(id) {
                    self.end_app(t);
                }
                // Shown as ended now; appd says how it is when it has ended it.
                if let Some(Ok(all)) = &mut self.usage {
                    all.iter_mut().filter(|a| a.id == *id).for_each(|a| (a.run, a.memory) = (Run::No, 0));
                }
            }
            Tap::Remove(_) => {}
            Tap::RemoveSure(id) => {
                s.page = Page::Apps;
                self.alarms.forget(id);
                self.usage_ask = Some(Ask::Remove(id.clone()));
                if let Some(Ok(all)) = &mut self.usage {
                    all.retain(|a| a.id != *id);
                }
            }
        }
        if matches!(tap, Tap::Activity(_) | Tap::App(_)) {
            self.usage_ask = Some(Ask::Usage);
        }
    }

    fn words(&self, s: impl Into<String>, t: TextRole, bold: bool, ink: Role) -> View<Msg> {
        let font = if bold { &self.semibold } else { &self.regular };
        text(s, font, self.style.text(t).size).color(self.style.color(ink))
    }

    /// Two or more choices side by side, one of them taken. `quiet`: one that stands under another.
    fn choices(&self, key: u64, quiet: bool, all: &[(&str, Tap, bool)]) -> View<Msg> {
        let st = &self.style;
        let one = |(i, (name, tap, on)): (usize, &(&str, Tap, bool))| {
            let (fill, ink) = match (on, quiet) {
                (true, false) => (Some(Role::Accent), Role::OnAccent),
                (true, true) => (Some(Role::AccentSoft), Role::OnAccentSoft),
                (false, _) => (None, Role::OnSurface),
            };
            let v = column(vec![self.words(*name, TextRole::Body, true, ink)])
                .cross(Cross::Center)
                .main(Main::Center)
                .width(Size::Grow(1.0))
                .height(Size::Fixed(style::TOUCH_MIN))
                .key(key + 1 + i as u64)
                .on_tap(Msg::Apps(tap.clone()));
            match fill {
                Some(f) => v.fill(st.color(f), st.radius(Radius::Full), 0.0),
                None => v,
            }
        };
        let v = row(all.iter().enumerate().map(one).collect()).spacing(4.0).padding(4.0);
        let v = if quiet {
            v.fill(st.color(Role::Veil), st.radius(Radius::Full), 0.0)
        } else {
            self.pane(v, Radius::Full, false)
        };
        v.key(key)
    }

    /// The page: its tabs, then what the tab holds, scrolling in one pane (as the health page: the pane's backdrop is
    /// then made only when the sky moves).
    fn tabbed(&self, first: &str, look: &Look, key: u64, rows: Vec<View<Msg>>) -> Vec<View<Msg>> {
        let tabs = [(first, Tap::Activity(false), !look.activity), ("Activity", Tap::Activity(true), look.activity)];
        let list = column(rows).spacing(self.style.space(Space::S)).cross(Cross::Stretch).scroll().key(key).grow(1.0);
        let pane = self.pane(column(vec![list]).cross(Cross::Stretch).padding(8.0), Radius::L, false);
        vec![self.choices(APPS, false, &tabs), pane.grow(1.0).key(APPS + 10)]
    }

    fn slab(&self, v: View<Msg>) -> View<Msg> {
        v.padding_each(14.0, 12.0, 14.0, 12.0).fill(self.style.color(Role::Veil), self.style.radius(Radius::M), 0.0)
    }

    /// Settings' Apps page.
    pub(crate) fn apps_page(&self, look: &Look) -> Vec<View<Msg>> {
        let all = match self.usage_words(APPS + 20) {
            Ok(all) => all,
            Err(why) => return self.tabbed("Apps", look, APPS + 11, vec![*why]),
        };
        if look.activity {
            return self.tabbed("Apps", look, APPS + 12, self.activity(all, None, look));
        }
        let mut rows = vec![];
        for (i, a) in all.iter().enumerate() {
            let size = bytes(a.app.saturating_add(a.data));
            rows.push(self.app_row(ROWS + i as u64, a, a.state().into(), size, None));
        }
        if rows.is_empty() {
            rows.push(self.words("No apps are installed.", TextRole::Label, false, Role::OnSurfaceDim).key(APPS + 21));
        }
        self.tabbed("Apps", look, APPS + 11, rows)
    }

    /// The apps as appd told them, or a line that says why there are none to show.
    fn usage_words(&self, key: u64) -> Result<&[AppUse], Box<View<Msg>>> {
        let say = |s: String| {
            let words = self.words(s, TextRole::Label, false, Role::OnSurfaceDim).width(Size::Grow(1.0));
            Err(Box::new(column(vec![words]).padding(10.0).key(key)))
        };
        match &self.usage {
            None => say("Asking the system…".into()),
            Some(Err(e)) => say(format!("The system does not say: {e}")),
            Some(Ok(all)) => Ok(all),
        }
    }

    /// An app in a list: its icon and name as the system knows them, a line under it, a number at its end, and how much
    /// of the most it is (0 to 1).
    fn app_row(&self, key: u64, a: &AppUse, sub: String, end: String, share: Option<f32>) -> View<Msg> {
        let st = &self.style;
        let tile = self.app_tile(&a.id).and_then(|t| self.tiles.get(t));
        let icon = tile.map_or_else(|| row(vec![]).size(40.0, 40.0), |t| self.small_icon(t, 40.0));
        let mut lines = vec![
            self.words(tile.map_or(&a.id, |t| &t.name).clone(), TextRole::Subheading, true, Role::OnSurface),
            self.words(sub, TextRole::Caption, false, Role::OnSurfaceDim),
        ];
        if let Some(s) = share {
            let lit = row(vec![]).height(Size::Fixed(4.0)).width(Size::Grow(s.clamp(0.02, 1.0)));
            let lit = lit.fill(st.color(Role::Accent), st.radius(Radius::Full), 0.0);
            let rest = spacer().width(Size::Grow((1.0 - s).max(0.0001)));
            lines.push(row(vec![lit, rest]).padding_each(0.0, 4.0, 0.0, 0.0));
        }
        let lines = column(lines).spacing(st.space(Space::Xxs)).cross(Cross::Stretch).width(Size::Grow(1.0));
        let end = self.words(end, TextRole::Label, false, Role::OnSurfaceDim);
        self.slab(row(vec![icon, lines, end]).spacing(st.space(Space::M)).cross(Cross::Center))
            .key(key)
            .on_tap(Msg::Apps(Tap::App(a.id.clone())))
    }

    fn unix(&self) -> i64 {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        t.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
    }

    /// The Activity tab: of every app, or of one. The period, the two times (the one tapped is what the chart shows), when
    /// it was, and with all apps, which ones.
    fn activity(&self, all: &[AppUse], one: Option<&AppUse>, look: &Look) -> Vec<View<Msg>> {
        let st = &self.style;
        let now = self.unix();
        let east = |t: i64| self.city.as_ref().map_or(0, |c| c.offset(t));
        let spans = spans(now, east(now), look.week);
        let chart = match one {
            Some(a) => bars(std::iter::once(a), &spans),
            None => bars(all.iter(), &spans),
        };
        let clock = |h: u32| {
            let t = i64::from(h) * 3600;
            (t + i64::from(east(t))).rem_euclid(86_400) / 3600
        };
        let day = |s: &Span| {
            let t = i64::from(s.0) * 3600;
            const NAMES: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
            NAMES[(t + i64::from(east(t))).div_euclid(86_400).rem_euclid(7) as usize]
        };
        let picked = look.bar.and_then(|b| spans.get(b));
        let when = match (picked, look.week) {
            (None, false) => "Last 24 hours".to_string(),
            (None, true) => "Last 7 days".into(),
            (Some(s), false) => format!("{:02}:00 to {:02}:00", clock(s.0), (clock(s.0) + 1) % 24),
            (Some(s), true) => day(s).into(),
        };
        let sum = chart.sum(look.bar);
        let period = [("24 hours", Tap::Week(false), !look.week), ("7 days", Tap::Week(true), look.week)];

        // The two times: what they come to for what is picked, and the choice of what the chart shows.
        let tile = |n: u64, name: &str, seen: bool| {
            let on = look.seen == seen;
            let (ms, cpu) = part(&sum, seen);
            let (fill, ink, dim) = match on {
                true => (Role::AccentSoft, Role::OnAccentSoft, Role::OnAccentSoft),
                false => (Role::Veil, Role::OnSurface, Role::OnSurfaceDim),
            };
            column(vec![
                self.words(name, TextRole::Caption, false, dim),
                self.words(time(ms), TextRole::Heading, true, ink),
                self.words(format!("{} of processor", time(cpu)), TextRole::Caption, false, dim),
            ])
            .spacing(st.space(Space::Xxs))
            .padding_each(14.0, 12.0, 8.0, 12.0)
            .width(Size::Grow(1.0))
            .fill(st.color(fill), st.radius(Radius::M), 0.0)
            .key(APPS + n)
            .on_tap(Msg::Apps(Tap::Seen(seen)))
        };
        let tiles = row(vec![tile(31, "In the background", false), tile(32, "On the screen", true)]).spacing(8.0);

        let most = chart.all.iter().map(|b| part(&b.1, look.seen).0).max().unwrap_or(0).max(1);
        let n = chart.all.len();
        let bar = |(i, (_, u)): (usize, &(Span, Use))| {
            let ms = part(u, look.seen).0;
            // An hour in which nothing ran is a mark on the ground line, one with a moment in it stands clear of it.
            let high = if ms == 0 { 3.0 } else { (CHART * ms as f32 / most as f32).max(9.0) };
            let ink = match (ms, look.bar) {
                (0, Some(b)) if b == i => st.color(Role::OnSurfaceDim),
                (0, _) => st.color_at(Role::OnSurfaceFaint, 0.5),
                (_, Some(b)) if b != i => st.color_at(Role::Accent, 0.35),
                _ => st.color(Role::Accent),
            };
            let lit = row(vec![]).height(Size::Fixed(high)).fill(ink, st.radius(Radius::Xs), 0.0);
            column(vec![spacer().grow(1.0), lit])
                .cross(Cross::Stretch)
                .padding_each(1.5, 0.0, 1.5, 0.0)
                .height(Size::Fixed(CHART + 16.0))
                .width(Size::Grow(1.0))
                .key(BARS + i as u64)
                .on_tap(Msg::Apps(Tap::Bar(i)))
                .on_drag_across(move |d| Msg::Apps(Tap::Slide(i, d)))
        };
        // The clock under every sixth hour, a letter or two under every day; "now" is the end.
        let mark = |(i, s): (usize, &Span)| {
            let words = match look.week {
                true => day(s).chars().take(2).collect(),
                false if i % 6 == 0 => format!("{:02}:00", clock(s.0)),
                false => return None,
            };
            let a = if look.week { ui::Align::Center } else { ui::Align::Start };
            Some(self.words(words, TextRole::Small, false, Role::OnSurfaceDim).align(a).width(Size::Grow(1.0)))
        };
        let graph = column(vec![
            self.words(when, TextRole::Label, true, Role::OnSurface).key(APPS + 33),
            row(chart.all.iter().enumerate().map(bar).collect()).key(APPS + 34 + u64::from(look.week)),
            row(spans.iter().enumerate().filter_map(mark).collect()),
        ]);
        let graph = graph.spacing(st.space(Space::Xs)).cross(Cross::Stretch);
        debug_assert!(n == 7 || n == 24);
        let mut rows = vec![
            self.choices(APPS + 40, true, &period),
            tiles,
            graph
                .padding_each(10.0, 12.0, 10.0, 10.0)
                .fill(st.color(Role::Veil), st.radius(Radius::M), 0.0)
                .key(APPS + 36),
        ];

        let say = |k: u64, s: &str| {
            let words = self.words(s, TextRole::Label, false, Role::OnSurfaceDim).width(Size::Grow(1.0));
            column(vec![words]).cross(Cross::Stretch).padding_each(10.0, 8.0, 10.0, 8.0).key(k)
        };
        if one.is_none() {
            let of = |a: &AppUse| part(&in_all(a, &spans, look.bar), look.seen);
            let mut ran: Vec<_> =
                all.iter().enumerate().map(|(i, a)| (i, a, of(a))).filter(|x| x.2 != (0, 0)).collect();
            ran.sort_by_key(|x| std::cmp::Reverse(x.2));
            let top = ran.first().map_or(1, |x| x.2.0.max(1));
            if ran.is_empty() {
                let none = if look.seen { "No app was on the screen." } else { "No app ran in the background." };
                rows.push(say(APPS + 37, none));
            }
            for (i, a, (ms, cpu)) in ran {
                let (sub, share) = (format!("{} of processor", time(cpu)), ms as f32 / top as f32);
                rows.push(self.app_row(ROWS + i as u64, a, sub, time(ms), Some(share)));
            }
        }
        rows.push(say(
            APPS + 38,
            "An app you leave gets 5 seconds to save, then the system pauses it. A paused app uses no processor.",
        ));
        rows
    }

    /// One app's page: what it is and holds, or what it did.
    pub(crate) fn app_page(&self, id: &str, look: &Look) -> Vec<View<Msg>> {
        let st = &self.style;
        let all = match self.usage_words(APPS + 20) {
            Ok(all) => all,
            Err(why) => return self.tabbed("Details", look, APPS + 13, vec![*why]),
        };
        let (Some(a), Some(t)) = (all.iter().find(|a| a.id == id), self.app_tile(id).map(|t| &self.tiles[t])) else {
            let gone = self.words("This app is not installed.", TextRole::Label, false, Role::OnSurfaceDim);
            return self.tabbed("Details", look, APPS + 13, vec![gone.key(APPS + 21)]);
        };
        let who = row(vec![
            self.small_icon(t, 56.0),
            column(vec![
                self.words(t.name.clone(), TextRole::Heading, true, Role::OnSurface),
                self.words(
                    format!("{} · version {}", a.state(), a.version),
                    TextRole::Caption,
                    false,
                    Role::OnSurfaceDim,
                ),
            ])
            .spacing(st.space(Space::Xxs))
            .width(Size::Grow(1.0)),
        ]);
        let who = who.spacing(st.space(Space::M)).cross(Cross::Center).padding_each(8.0, 8.0, 8.0, 8.0).key(APPS + 50);
        if look.activity {
            let mut rows = vec![who];
            rows.extend(self.activity(all, Some(a), look));
            return self.tabbed("Details", look, APPS + 14, rows);
        }
        let button = |k: u64, name: &str, (fill, ink): (Role, Role), tap: Tap| {
            column(vec![self.words(name, TextRole::Body, true, ink)])
                .cross(Cross::Center)
                .main(Main::Center)
                .width(Size::Grow(1.0))
                .height(Size::Fixed(52.0))
                .fill(st.color(fill), st.radius(Radius::Full), 0.0)
                .key(k)
                .on_tap(Msg::Apps(tap))
        };
        let mut act = vec![button(APPS + 51, "Open", (Role::Accent, Role::OnAccent), Tap::Open(id.into()))];
        if a.run != Run::No {
            act.push(button(APPS + 52, "Stop", (Role::Veil, Role::OnSurface), Tap::Stop(id.into())));
        }
        let fact = |k: u64, name: &str, what: String| {
            self.slab(row(vec![
                self.words(name, TextRole::Body, false, Role::OnSurface).width(Size::Grow(1.0)),
                self.words(what, TextRole::Body, false, Role::OnSurfaceDim),
            ]))
            .key(k)
        };
        let heading = |k: u64, s: &str| {
            let words = self.words(s, TextRole::Label, true, Role::OnSurfaceDim);
            words.padding_each(6.0, 8.0, 6.0, 0.0).key(k)
        };
        let least = if a.more { "over " } else { "" };
        let mut rows = vec![
            who,
            row(act).spacing(8.0),
            heading(APPS + 53, "Storage"),
            fact(APPS + 54, "App", bytes(a.app)),
            fact(APPS + 55, "What it saved", format!("{least}{}", bytes(a.data))),
            heading(APPS + 56, "What it can reach"),
            fact(APPS + 57, "Internet", "No".into()),
            fact(APPS + 58, "Your files", "Only ones you pick".into()),
        ];
        // Only for an app that wanted to ring: a switch, once it has been answered (D153).
        let may = self.alarms.may(id);
        if may != crate::alarms::May::Ask {
            let yes = may == crate::alarms::May::Yes;
            let to = |on: bool| crate::alarms::Tap::Allow(id.into(), on);
            let v = fact(APPS + 65, "Alarms", if yes { "On · tap to turn off" } else { "Off · tap to turn on" }.into());
            rows.push(v.on_tap(Msg::Alarm(to(!yes))));
        }
        if a.run != Run::No {
            rows.insert(2, fact(APPS + 59, "Memory now", bytes(a.memory)));
        }
        // Asked first: the way back comes where the button was tapped, so a double tap removes nothing.
        if look.removing {
            rows.push(row(vec![button(APPS + 63, "Keep", (Role::Veil, Role::OnSurface), Tap::Remove(false))]));
            let sure = (Role::Danger, Role::OnDanger);
            rows.push(row(vec![button(APPS + 62, "Remove with all it saved", sure, Tap::RemoveSure(id.into()))]));
        } else {
            rows.push(row(vec![button(APPS + 64, "Remove app", (Role::Veil, Role::Danger), Tap::Remove(true))]));
        }
        self.tabbed("Details", look, APPS + 13, rows)
    }
}

/// A PC run's answer (shots): a few apps with a day and a week behind them.
pub fn fake(ids: &[&str], now: i64) -> Vec<AppUse> {
    let this = u32::try_from(now / 3600).unwrap_or(0);
    let one = |(n, id): (usize, &&str)| {
        let k = n as u32 + 1;
        // Used at some hours of the waking day, each time with a few seconds of saving after it.
        let used = |h: &u32| (7..23).contains(&(h % 24)) && (h * 7 + k * 5).is_multiple_of(3 + k);
        let hours = (this.saturating_sub(167)..=this).filter(used).map(|h| {
            let front = u64::from((h * 37 + k * 11) % 23 + 1) * 41_000 / u64::from(k);
            let back = u64::from((h * 13 + k) % 4 + 1) * 4_800;
            (h, Use { front, back, front_cpu: front / 40, back_cpu: back / 30 })
        });
        AppUse {
            id: id.to_string(),
            version: 3,
            run: [Run::Frozen, Run::No, Run::Hidden][n % 3],
            memory: 6_100_000 + u64::from(k) * 1_300_000,
            app: 600_000 + u64::from(k) * 210_000,
            data: u64::from(k) * 16_384,
            more: false,
            hours: hours.collect(),
        }
    };
    ids.iter().enumerate().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Settings;

    fn home() -> Home {
        let mut h = crate::home::tests::home();
        let own = |n: &str| crate::home::Own { id: format!("org.x.{n}"), name: n.into(), icon: None };
        h.tiles = crate::home::tiles(&[own("zed"), own("Abe")], &[], &[], false);
        h.settings = Some(Settings::default());
        h
    }

    fn tap(h: &mut Home, t: Tap) {
        ui::App::update(h, Msg::Apps(t));
    }

    #[test]
    fn the_period_follows_the_owners_clock() {
        // 10:30 UTC on day 20,000.
        let now = 20_000 * 86_400 + 37_800;
        let h = spans(now, 0, false);
        assert_eq!((h.len(), h[23], h[0]), (24, Span(480_010, 480_010), Span(479_987, 479_987)));
        let d = spans(now, 0, true);
        assert_eq!((d.len(), d[6]), (7, Span(480_000, 480_023)));
        // Two hours ahead of UTC a day starts two hours sooner; at 23:00 UTC it is tomorrow there.
        assert_eq!(spans(now, 7200, true)[6], Span(479_998, 480_021));
        assert_eq!(spans(now + 45_000, 7200, true)[6], Span(480_022, 480_045));
        // Days join without a gap or an overlap, half-hour zones too.
        for east in [0, 7200, 20_700, -12_600] {
            assert!(spans(now, east, true).windows(2).all(|w| w[0].1 + 1 == w[1].0), "{east}");
        }
        assert_eq!(spans(0, -3600, true).len(), 7, "a clock at 1970");
    }

    #[test]
    fn every_hour_counts_once_and_an_apps_part_is_its_share_of_the_bar() {
        let now = 1_800_000_000;
        let all = fake(&["a", "b", "c"], now);
        for (east, week) in [(0, false), (0, true), (20_700, true)] {
            let spans = spans(now, east, week);
            let b = bars(all.iter(), &spans);
            for (i, s) in spans.iter().enumerate() {
                let mut plain = Use::default();
                all.iter().flat_map(|a| &a.hours).filter(|h| (s.0..=s.1).contains(&h.0)).for_each(|h| plain.add(&h.1));
                assert_eq!(b.all[i].1, plain);
                let mut parts = Use::default();
                all.iter().for_each(|a| parts.add(&in_all(a, &spans, Some(i))));
                assert_eq!(parts, plain);
            }
            let mut parts = Use::default();
            all.iter().for_each(|a| parts.add(&in_all(a, &spans, None)));
            assert_eq!(parts, b.sum(None));
            assert_eq!(in_all(&all[0], &spans, Some(99)), Use::default());
        }
    }

    #[test]
    fn times_read_well() {
        let t = [0, 40, 400, 5000, 9_960, 59_999, 60_000, 3_600_000, 4_320_000].map(time);
        assert_eq!(t, ["0 s", "under 0.1 s", "0.4 s", "5 s", "10 s", "59 s", "1 min", "1 h", "1 h 12 min"]);
        assert_eq!([0, 1, 1_500_000, 2_000_000_000].map(bytes), ["0 KB", "1 KB", "1.5 MB", "2.0 GB"]);
    }

    #[test]
    fn a_day_looked_at_stays_when_an_app_is_opened_and_back_goes_one_page_at_a_time() {
        let mut h = home();
        ui::App::update(&mut h, Msg::SettingsRow(7));
        assert!(h.apps_open());
        assert_eq!(h.usage_ask.take(), Some(Ask::Usage));
        let now = 1_800_000_000;
        h.took_usage(Ok(fake(&["org.x.zed", "org.x.Abe"], now)));
        assert_eq!(h.usage.as_ref().unwrap().as_ref().unwrap()[0].id, "org.x.Abe", "by name, any case");
        tap(&mut h, Tap::Activity(true));
        tap(&mut h, Tap::Week(true));
        tap(&mut h, Tap::Bar(2));
        tap(&mut h, Tap::App("org.x.zed".into()));
        let look = h.settings.as_ref().unwrap().apps.clone();
        assert!(look.activity && look.week && look.bar == Some(2));
        ui::App::update(&mut h, Msg::SettingsBack);
        assert!(matches!(h.settings.as_ref().unwrap().page, Page::Apps));
        ui::App::update(&mut h, Msg::SettingsBack);
        assert!(matches!(h.settings.as_ref().unwrap().page, Page::Main) && !h.apps_open());
    }

    #[test]
    fn a_finger_slides_along_the_bars() {
        let mut h = home();
        ui::App::update(&mut h, Msg::SettingsRow(7));
        let bar = (h.width - SIDES) / 24.0;
        let go = |h: &mut Home, dx: f32, phase| tap(h, Tap::Slide(5, Drag { phase, dx, dy: 0.0, vx: 0.0, vy: 0.0 }));
        let at = |h: &Home| h.settings.as_ref().unwrap().apps.bar;
        go(&mut h, bar * 0.2, Phase::Start);
        assert_eq!(at(&h), Some(5));
        go(&mut h, bar * 3.1, Phase::Move);
        assert_eq!(at(&h), Some(8));
        go(&mut h, -9999.0, Phase::Move);
        assert_eq!(at(&h), Some(0));
        go(&mut h, 9999.0, Phase::Move);
        go(&mut h, 9999.0, Phase::End);
        assert_eq!(at(&h), Some(23), "it stays where the finger left it");
        tap(&mut h, Tap::Bar(23));
        assert_eq!(at(&h), None, "tapped again: all of it");
    }

    #[test]
    fn removing_takes_a_second_word_and_anything_else_takes_the_first_back() {
        let mut h = home();
        ui::App::update(&mut h, Msg::SettingsRow(7));
        h.took_usage(Ok(fake(&["org.x.zed", "org.x.Abe"], 1_800_000_000)));
        tap(&mut h, Tap::App("org.x.zed".into()));
        h.usage_ask = None;
        tap(&mut h, Tap::Remove(true));
        assert!(h.settings.as_ref().unwrap().apps.removing && h.usage_ask.is_none());
        tap(&mut h, Tap::Activity(true));
        assert!(!h.settings.as_ref().unwrap().apps.removing);
        tap(&mut h, Tap::Remove(true));
        ui::App::update(&mut h, Msg::SettingsBack);
        assert!(!h.settings.as_ref().unwrap().apps.removing);
        tap(&mut h, Tap::RemoveSure("org.x.zed".into()));
        assert_eq!(h.usage_ask.take(), Some(Ask::Remove("org.x.zed".into())));
        assert_eq!(h.usage.as_ref().unwrap().as_ref().unwrap().len(), 1);
    }

    #[test]
    fn every_page_draws_with_nothing_known_and_with_an_app_gone() {
        let mut h = home();
        for usage in [None, Some(Err("gone".to_string())), Some(Ok(vec![])), Some(Ok(fake(&["org.x.zed"], 1)))] {
            h.usage = usage;
            for activity in [false, true] {
                for week in [false, true] {
                    let look = Look { activity, week, bar: Some(99), ..Default::default() };
                    h.apps_page(&look);
                    h.app_page("org.x.zed", &look);
                    h.app_page("org.x.none", &look);
                }
            }
        }
    }
}
