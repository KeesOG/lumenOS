//! Alarms (D153): what apps asked the system to ring for, as data. No app code runs to ring: the system keeps the
//! time, wakes the phone and shows the ringing screen itself.

use crate::cards::clean;
use crate::home::{Home, Msg, Tile};
use style::{Elevation, Radius, Role, Space, TextRole};
use ui::{Align, Cross, Main, Size, View, column, row, spacer, text};

/// The ringing screen and the sheet that asks, their parts after them.
const RING: u64 = 7300;
const ASK: u64 = 7320;

/// What the owner tapped.
#[derive(Clone, Debug, PartialEq)]
pub enum Tap {
    Stop,
    Snooze,
    /// Whether this app may ring: the sheet's answer, or the switch on its page.
    Allow(String, bool),
}

/// Alarms one app may have, and apps that may have some (the file and a loop over them stay small).
pub const PER_APP: usize = 32;
const APPS: usize = 32;
const TITLE: usize = 48;
/// Where the shell keeps them, and how much of the file it reads.
pub const FILE: &str = "/data/lumen/shell/alarms";
const FILE_MAX: u64 = 256 * 1024;
/// An alarm rings this long (s), then rests [`AGAIN`] (as after Snooze) and rings again, [`TRIES`] times in all.
pub const RINGS: u64 = 120;
pub const AGAIN: u64 = 600;
const TRIES: u8 = 3;
/// One the phone was off for still rings when it is this late (s); later it is missed.
const LATE: u64 = 600;
const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    /// Seconds since 1970, once.
    At(u64),
    /// A minute of the owner's day, on these weekdays (bit 0: Monday).
    Days { minute: u16, days: u8 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alarm {
    pub app: String,
    pub id: u32,
    pub title: String,
    when: When,
    /// When it rings next.
    due: u64,
    /// How often it rang without an answer.
    tries: u8,
    /// A reminder: felt once, over when nobody answers.
    quiet: bool,
}

/// Whether an app may set alarms: asked once (D153).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum May {
    Ask,
    Yes,
    No,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alarms {
    list: Vec<Alarm>,
    /// The owner's answers.
    may: Vec<(String, bool)>,
    /// What rings now: its app and number, and since when.
    ringing: Option<(String, u32, u64)>,
}

/// The first moment after `now` that is `minute` on one of `days`, where `east(t)` is the zone's seconds at `t`.
/// The zone is asked again at the moment found: the night the clock changes, an alarm keeps the time on the clock.
fn next(minute: u16, days: u8, now: u64, east: &dyn Fn(i64) -> i64) -> Option<u64> {
    let now = i64::try_from(now).ok()?;
    let today = now.checked_add(east(now))?.div_euclid(DAY);
    (0..=8).find_map(|n| {
        let day = today.checked_add(n)?;
        // 1970-01-01 was a Thursday.
        let weekday = (day.checked_add(3)?).rem_euclid(7);
        if days & (1 << weekday) == 0 {
            return None;
        }
        let local = day.checked_mul(DAY)?.checked_add(i64::from(minute) * 60)?;
        let near = local.checked_sub(east(local))?;
        let t = local.checked_sub(east(near))?;
        u64::try_from(t).ok().filter(|_| t > now)
    })
}

impl When {
    /// What `m` asks for; None: nothing (the alarm goes).
    fn of(m: &appproto::Alarm) -> Option<When> {
        match (m.at, m.days & 0x7f) {
            (0, 0) => None,
            (0, days) => (m.minute < 1440).then_some(When::Days { minute: m.minute, days }),
            (at, _) => Some(When::At(at)),
        }
    }

    fn next(self, now: u64, east: &dyn Fn(i64) -> i64) -> Option<u64> {
        match self {
            When::At(t) => Some(t).filter(|t| *t > now),
            When::Days { minute, days } => next(minute, days, now, east),
        }
    }
}

impl Alarms {
    pub fn may(&self, app: &str) -> May {
        match self.may.iter().find(|m| m.0 == app) {
            None => May::Ask,
            Some((_, true)) => May::Yes,
            Some((_, false)) => May::No,
        }
    }

    /// The owner's answer, or the switch on the app's page. Off: its alarms stay, and stay silent.
    pub fn allow(&mut self, app: &str, yes: bool) {
        match self.may.iter_mut().find(|m| m.0 == app) {
            Some(m) => m.1 = yes,
            None => self.may.push((app.into(), yes)),
        }
        if !yes && self.ringing.as_ref().is_some_and(|r| r.0 == app) {
            self.ringing = None;
        }
    }

    /// `app` sets, changes or takes away one of its alarms. False: it has too many.
    pub fn set(&mut self, app: &str, m: &appproto::Alarm, now: u64, east: &dyn Fn(i64) -> i64) -> bool {
        let made = When::of(m).and_then(|when| {
            let title = clean(&m.title, TITLE);
            Some(Alarm { app: app.into(), id: m.id, title, when, due: when.next(now, east)?, tries: 0, quiet: m.quiet })
        });
        let at = self.list.iter().position(|a| a.app == app && a.id == m.id);
        if self.ringing.as_ref().is_some_and(|r| r.0 == app && r.1 == m.id) {
            self.ringing = None;
        }
        match (made, at) {
            (Some(a), Some(i)) => {
                if let Some(old) = self.list.get_mut(i) {
                    *old = a;
                }
            }
            (Some(a), None) => {
                let own = self.list.iter().filter(|a| a.app == app).count();
                if own >= PER_APP || self.list.len() >= PER_APP * APPS {
                    return false;
                }
                self.list.push(a);
            }
            (None, Some(i)) => drop(self.list.remove(i)),
            (None, None) => {}
        }
        true
    }

    /// The app was removed: nothing of it stays.
    pub fn forget(&mut self, app: &str) {
        self.list.retain(|a| a.app != app);
        self.may.retain(|m| m.0 != app);
        self.ringing.take_if(|r| r.0 == app);
    }

    /// The owner's zone changed: a time of day is another moment. One that waits after Snooze keeps its wait.
    pub fn moved(&mut self, now: u64, east: &dyn Fn(i64) -> i64) {
        for a in self.list.iter_mut().filter(|a| a.tries == 0 && matches!(a.when, When::Days { .. })) {
            a.due = a.when.next(now, east).unwrap_or(a.due);
        }
    }

    /// Whether `app` has set any.
    pub fn has(&self, app: &str) -> bool {
        self.list.iter().any(|a| a.app == app)
    }

    /// What rings now.
    pub fn ringing(&self) -> Option<&Alarm> {
        let (app, id, _) = self.ringing.as_ref()?;
        self.list.iter().find(|a| a.app == *app && a.id == *id)
    }

    /// Whether what rings is only a reminder.
    pub fn quiet(&self) -> bool {
        self.ringing().is_some_and(|a| a.quiet)
    }

    /// The next moment something is to happen: an alarm due, or the ringing one's end.
    pub fn next_at(&self) -> Option<u64> {
        if let Some((_, _, since)) = &self.ringing {
            return Some(since.saturating_add(RINGS));
        }
        self.list.iter().filter(|a| self.may(&a.app) == May::Yes).map(|a| a.due).min()
    }

    /// The time is `now`: starts what is due (one at a time), ends what rang long enough. True: something changed.
    pub fn tick(&mut self, now: u64, east: &dyn Fn(i64) -> i64) -> bool {
        let before = self.clone();
        if self.ringing.as_ref().is_some_and(|r| now >= r.2.saturating_add(RINGS)) {
            self.rest(now, east);
        }
        // Those the phone was off for too long go by; so do an app's that may not ring.
        for i in (0..self.list.len()).rev() {
            let Some(a) = self.list.get(i) else { continue };
            let silent = self.may(&a.app) != May::Yes;
            let on = self.ringing.as_ref().is_some_and(|r| r.0 == a.app && r.1 == a.id);
            if !on && a.due <= now && (silent || now - a.due > LATE) {
                self.over(i, now, east);
            }
        }
        if self.ringing.is_none() {
            let due = self.list.iter().filter(|a| a.due <= now).min_by_key(|a| a.due);
            self.ringing = due.map(|a| (a.app.clone(), a.id, now));
        }
        *self != before
    }

    /// Alarm `i` is done for this time: a repeating one waits for its next, another goes.
    fn over(&mut self, i: usize, now: u64, east: &dyn Fn(i64) -> i64) {
        let Some(a) = self.list.get_mut(i) else { return };
        match a.when.next(now, east) {
            Some(t) => (a.due, a.tries) = (t, 0),
            None => drop(self.list.remove(i)),
        }
    }

    fn take(&mut self) -> Option<usize> {
        let (app, id, _) = self.ringing.take()?;
        self.list.iter().position(|a| a.app == app && a.id == id)
    }

    /// The owner stopped it.
    pub fn stop(&mut self, now: u64, east: &dyn Fn(i64) -> i64) {
        if let Some(i) = self.take() {
            self.over(i, now, east);
        }
    }

    /// The owner wants it again in ten minutes, as often as they ask.
    pub fn snooze(&mut self, now: u64) {
        if let Some(a) = self.take().and_then(|i| self.list.get_mut(i)) {
            (a.due, a.tries) = (now.saturating_add(AGAIN), 1);
        }
    }

    /// Nobody answered: again later, a few times.
    fn rest(&mut self, now: u64, east: &dyn Fn(i64) -> i64) {
        let Some(i) = self.take() else { return };
        match self.list.get_mut(i) {
            Some(a) if !a.quiet && a.tries + 1 < TRIES => (a.due, a.tries) = (now.saturating_add(AGAIN), a.tries + 1),
            _ => self.over(i, now, east),
        }
    }

    /// What the file holds. Programs the shell started itself (dev) are not kept.
    pub fn saved(&self) -> String {
        let kept = |app: &str| !app.starts_with("dev:");
        let mut s = String::new();
        for (app, yes) in self.may.iter().filter(|m| kept(&m.0)) {
            s += &format!("may\t{app}\t{}\t.\n", u8::from(*yes));
        }
        for a in self.list.iter().filter(|a| kept(&a.app)) {
            let (at, minute, days) = match a.when {
                When::At(t) => (t, 0, 0),
                When::Days { minute, days } => (0, minute, days),
            };
            s += &format!(
                "at\t{}\t{}\t{at}\t{minute}\t{days}\t{}\t{}\t{}\t{}\t.\n",
                a.app,
                a.id,
                a.due,
                a.tries,
                u8::from(a.quiet),
                a.title
            );
        }
        s
    }

    /// The alarms in the file's `bytes`; a line that is not whole is left out.
    pub fn read(bytes: &[u8]) -> Alarms {
        let mut all = Alarms::default();
        for line in String::from_utf8_lossy(bytes).lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f.as_slice() {
                ["may", app, yes, "."] if !app.is_empty() => all.allow(app, *yes == "1"),
                ["at", app, id, at, minute, days, due, tries, quiet, title, "."] if !app.is_empty() => {
                    let read = || {
                        let (at, minute, days) = (at.parse().ok()?, minute.parse().ok()?, days.parse().ok()?);
                        let m = appproto::Alarm {
                            id: id.parse().ok()?,
                            title: (*title).into(),
                            at,
                            minute,
                            days,
                            quiet: *quiet == "1",
                        };
                        let (when, title) = (When::of(&m)?, clean(title, TITLE));
                        let (due, tries) = (due.parse().ok()?, tries.parse::<u8>().ok()?.min(TRIES));
                        Some(Alarm { app: (*app).into(), id: m.id, title, when, due, tries, quiet: m.quiet })
                    };
                    let own = all.list.iter().filter(|a| a.app == *app).count();
                    all.list.extend(read().filter(|_| own < PER_APP && all.list.len() < PER_APP * APPS));
                }
                _ => {}
            }
        }
        all
    }

    pub fn load() -> Alarms {
        use std::io::Read;
        let mut bytes = vec![];
        // No file: no alarms yet.
        let _ = std::fs::File::open(FILE).and_then(|f| f.take(FILE_MAX).read_to_end(&mut bytes));
        Alarms::read(&bytes)
    }
}

impl Home {
    /// The seconds the owner's clock is ahead of UTC at a moment.
    fn east(&self) -> impl Fn(i64) -> i64 + use<> {
        let city = self.city;
        move |t| city.map_or(0, |c| i64::from(c.offset(t)))
    }

    /// The app of `tile` sets an alarm. False: it has too many.
    pub fn alarm(&mut self, tile: usize, m: &appproto::Alarm, now: u64) -> bool {
        let (east, app) = (self.east(), self.tiles.get(tile).and_then(Tile::app));
        app.is_none_or(|app| self.alarms.set(&app, m, now, &east))
    }

    /// The time is `now`: whether an alarm started or ended.
    pub fn alarms_tick(&mut self, now: u64) -> bool {
        let east = self.east();
        self.alarms.tick(now, &east)
    }

    /// The owner chose another city.
    pub fn alarms_moved(&mut self, now: u64) {
        let east = self.east();
        self.alarms.moved(now, &east);
    }

    pub fn alarm_tap(&mut self, t: Tap, now: u64) {
        let east = self.east();
        match t {
            Tap::Stop => self.alarms.stop(now, &east),
            Tap::Snooze => self.alarms.snooze(now),
            Tap::Allow(app, yes) => self.alarms.allow(&app, yes),
        }
    }

    /// Two buttons' look: words in the middle of a round pane.
    fn alarm_button(&self, key: u64, words: &str, (fill, ink): (Role, Role), high: f32, t: Tap) -> View<Msg> {
        let n = &self.night;
        column(vec![text(words, &self.semibold, n.text(TextRole::Title).size).color(n.color(ink))])
            .cross(Cross::Center)
            .main(Main::Center)
            .height(Size::Fixed(high))
            .fill(n.color(fill), n.radius(Radius::Full), 0.0)
            .key(key)
            .on_tap(Msg::Alarm(t))
    }

    /// The ringing screen: over everything, the lock too. What the alarm says is for the owner only: with the phone
    /// locked by a PIN it shows whose it is and no more.
    pub(crate) fn ring_screen(&self) -> Option<View<Msg>> {
        let a = self.alarms.ringing()?;
        let n = &self.night;
        let tile = self.tiles.iter().find(|t| t.app().as_deref() == Some(&a.app));
        let hidden = self.lock.is_some() && self.pin_state.as_ref().is_none_or(|s| s.pin);
        let title = if hidden || a.title.is_empty() { "Alarm" } else { &a.title };
        let mut parts = vec![
            spacer().grow(1.0),
            text(self.clock.clone(), &self.semibold, 84.0)
                .color(n.color(Role::OnGlass))
                .align(Align::Center)
                .key(RING + 1),
            text(title, &self.semibold, n.text(TextRole::Heading).size)
                .color(n.color(Role::OnGlass))
                .align(Align::Center)
                .key(RING + 2),
        ];
        if let Some(t) = tile {
            let name =
                text(t.name.clone(), &self.regular, n.text(TextRole::Body).size).color(n.color(Role::OnGlassDim));
            parts.push(
                row(vec![self.small_icon(t, 24.0), name])
                    .main(Main::Center)
                    .cross(Cross::Center)
                    .spacing(8.0)
                    .key(RING + 3),
            );
        }
        parts.push(spacer().grow(1.4));
        let snooze = self.alarm_button(RING + 4, "Snooze 10 min", (Role::Accent, Role::OnAccent), 88.0, Tap::Snooze);
        let stop = self.alarm_button(RING + 5, "Stop", (Role::GlassStrong, Role::OnGlass), 72.0, Tap::Stop);
        parts.push(column(vec![snooze, stop]).cross(Cross::Stretch).spacing(14.0).padding_each(28.0, 0.0, 28.0, 0.0));
        let page = column(parts).cross(Cross::Stretch).spacing(10.0).padding_each(0.0, 44.0, 0.0, 44.0).grow(1.0);
        let over = column(vec![page.key(RING + 6)]).cross(Cross::Stretch).wash(n.color_at(Role::Scrim, 0.6));
        Some(over.on_tap(Msg::Ignore).key(RING))
    }

    /// The question an app's first alarm asks (D153), over that app only.
    pub(crate) fn alarm_sheet(&self) -> Option<View<Msg>> {
        let t = self.tiles.get(self.open?)?;
        let app = t.app().filter(|a| self.alarms.may(a) == May::Ask && self.alarms.has(a))?;
        let st = &self.style;
        let line = |s: String, bold: bool, r: TextRole, ink: Role| {
            let font = if bold { &self.semibold } else { &self.regular };
            text(s, font, st.text(r).size).color(st.color(ink))
        };
        let button = |key: u64, words: &str, (fill, ink): (Role, Role), yes: bool| {
            column(vec![line(words.into(), true, TextRole::Subheading, ink)])
                .cross(Cross::Center)
                .main(Main::Center)
                .height(Size::Fixed(56.0))
                .fill(st.color(fill), st.radius(Radius::Full), 0.0)
                .key(key)
                .on_tap(Msg::Alarm(Tap::Allow(app.clone(), yes)))
        };
        let who = row(vec![
            self.small_icon(t, 44.0),
            line(format!("Let {} ring?", t.name), true, TextRole::Heading, Role::OnSurface).grow(1.0),
        ]);
        let sheet = column(vec![
            who.cross(Cross::Center).spacing(14.0),
            line(
                "At the times you set, the screen turns on and the phone buzzes, also when the app is closed.".into(),
                false,
                TextRole::Body,
                Role::OnSurfaceDim,
            ),
            button(ASK + 2, "Allow", (Role::Accent, Role::OnAccent), true),
            button(ASK + 3, "Don't allow", (Role::Veil, Role::OnSurface), false),
            line("You can change this in Settings > Apps.".into(), false, TextRole::Label, Role::OnSurfaceDim),
        ])
        .spacing(st.space(Space::M))
        .cross(Cross::Stretch)
        .padding(20.0)
        .fill(st.color(Role::SurfaceRaised), st.radius(Radius::Xl), st.elevation(Elevation::High))
        .key(ASK + 1);
        let over = column(vec![spacer().grow(1.0), sheet]).cross(Cross::Stretch).padding(14.0);
        Some(over.wash(st.color(Role::Scrim)).on_tap(Msg::Ignore).key(ASK))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday 2026-12-28 00:00 UTC.
    const MONDAY: u64 = 1_798_416_000;
    const UTC: &dyn Fn(i64) -> i64 = &|_| 0;

    fn at(id: u32, at: u64) -> appproto::Alarm {
        appproto::Alarm { id, title: "Tea".into(), at, ..Default::default() }
    }
    fn daily(id: u32, minute: u16, days: u8) -> appproto::Alarm {
        appproto::Alarm { id, title: "Up".into(), minute, days, ..Default::default() }
    }
    fn allowed() -> Alarms {
        let mut a = Alarms::default();
        a.allow("clock", true);
        a
    }

    #[test]
    fn a_time_of_day_comes_on_its_weekdays_in_the_owners_zone() {
        let seven = MONDAY + 7 * 3600;
        assert_eq!(next(420, 0b1, MONDAY, UTC), Some(seven));
        // At the moment itself: the next one, a week on.
        assert_eq!(next(420, 0b1, seven, UTC), Some(seven + 7 * 86_400));
        assert_eq!(next(420, 0b10, seven, UTC), Some(seven + 86_400));
        assert_eq!(next(420, 0b111_1111, MONDAY, &|_| 3600), Some(seven - 3600));
        assert_eq!(next(420, 0, MONDAY, UTC), None);
        // The clock goes an hour forward at 02:00 on Tuesday: 07:00 stays 07:00 on the clock.
        let change = (MONDAY + 86_400 + 2 * 3600) as i64;
        let summer = move |t: i64| if t >= change { 3600 } else { 0 };
        assert_eq!(next(420, 0b10, MONDAY, &summer), Some(seven + 86_400 - 3600));
    }

    #[test]
    fn it_rings_rests_and_gives_up() {
        let mut a = allowed();
        assert!(a.set("clock", &at(1, MONDAY + 60), MONDAY, UTC));
        assert_eq!(a.next_at(), Some(MONDAY + 60));
        assert!(!a.tick(MONDAY + 59, UTC));
        let mut t = MONDAY + 60;
        for _ in 0..TRIES {
            assert!(a.tick(t, UTC) && a.ringing().is_some_and(|r| r.title == "Tea"));
            assert_eq!(a.next_at(), Some(t + RINGS));
            assert!(a.tick(t + RINGS, UTC) && a.ringing().is_none());
            t += RINGS + AGAIN;
        }
        assert_eq!((a.next_at(), a.list.len()), (None, 0));
    }

    #[test]
    fn a_reminder_comes_once() {
        let mut a = allowed();
        a.set("clock", &appproto::Alarm { quiet: true, ..at(1, MONDAY + 60) }, MONDAY, UTC);
        a.tick(MONDAY + 60, UTC);
        assert!(a.quiet());
        a.tick(MONDAY + 60 + RINGS, UTC);
        assert!(a.ringing().is_none() && !a.has("clock"));
    }

    #[test]
    fn stop_and_snooze() {
        let mut a = allowed();
        a.set("clock", &daily(1, 1, 0b111_1111), MONDAY, UTC);
        a.tick(MONDAY + 60, UTC);
        a.snooze(MONDAY + 70);
        assert_eq!((a.ringing(), a.next_at()), (None, Some(MONDAY + 70 + AGAIN)));
        a.tick(MONDAY + 70 + AGAIN, UTC);
        a.stop(MONDAY + 80 + AGAIN, UTC);
        assert_eq!((a.ringing(), a.next_at()), (None, Some(MONDAY + 86_460)));
        // Two at the same time: one after the other.
        a.set("clock", &at(2, MONDAY + 86_460), MONDAY + 1000, UTC);
        a.tick(MONDAY + 86_460, UTC);
        let first = a.ringing().map(|r| r.id);
        a.stop(MONDAY + 86_465, UTC);
        a.tick(MONDAY + 86_465, UTC);
        assert!(a.ringing().is_some_and(|r| Some(r.id) != first));
    }

    #[test]
    fn only_an_app_that_may_rings_and_a_missed_one_goes_by() {
        let mut a = Alarms::default();
        a.set("x", &at(1, MONDAY + 60), MONDAY, UTC);
        assert_eq!((a.may("x"), a.next_at()), (May::Ask, None));
        a.allow("x", true);
        a.tick(MONDAY + 60, UTC);
        assert!(a.ringing().is_some());
        a.allow("x", false);
        assert!(a.ringing().is_none() && a.next_at().is_none());
        a.tick(MONDAY + 61, UTC);
        assert!(a.ringing().is_none() && a.list.is_empty());
        let mut b = allowed();
        b.set("clock", &daily(1, 1, 0b111_1111), MONDAY, UTC);
        b.tick(MONDAY + 60 + LATE + 1, UTC);
        assert_eq!((b.ringing(), b.next_at()), (None, Some(MONDAY + 86_460)));
        b.forget("clock");
        assert_eq!(b, Alarms::default());
    }

    #[test]
    fn an_app_has_a_limit_and_takes_its_own_away() {
        let mut a = allowed();
        for i in 0..PER_APP as u32 {
            assert!(a.set("clock", &at(i, MONDAY + 60), MONDAY, UTC));
        }
        assert!(!a.set("clock", &at(999, MONDAY + 60), MONDAY, UTC));
        assert!(a.set("other", &at(1, MONDAY + 60), MONDAY, UTC));
        a.set("clock", &at(1, 0), MONDAY, UTC);
        assert_eq!(a.list.len(), PER_APP);
        assert!(a.list.iter().any(|x| x.app == "other" && x.id == 1));
        a.set("clock", &daily(5, 1440, 0xff), MONDAY, UTC);
        assert_eq!(a.list.len(), PER_APP - 1, "no such minute");
    }

    #[test]
    fn the_file_comes_back_and_broken_lines_do_not() {
        let mut a = allowed();
        a.allow("no", false);
        a.set("clock", &daily(1, 420, 0b1_1111), MONDAY, UTC);
        a.set("clock", &at(2, MONDAY + 90), MONDAY, UTC);
        let s = a.saved();
        assert_eq!(Alarms::read(s.as_bytes()), a);
        for cut in 0..s.len() {
            let b = Alarms::read(&s.as_bytes()[..cut]);
            assert!(b.list.iter().all(|x| a.list.contains(x)) && b.may.iter().all(|m| a.may.contains(m)));
        }
        assert_eq!(
            Alarms::read(b"at\tx\t1\t0\t9999\t255\t1\t1\t0\tT\t.\nat\t\t\nmay\t\t1\t.\n\xff\xfe"),
            Alarms::default()
        );
    }

    /// Every word of a view.
    fn words(v: &View<Msg>) -> String {
        let own = v.label.as_ref().map_or(String::new(), |l| format!("{l:?} "));
        own + &v.children.iter().map(words).collect::<String>()
    }

    #[test]
    fn a_locked_phone_says_whose_alarm_it_is_and_no_more_and_the_first_one_asks() {
        let mut h = Home { tiles: crate::home::tiles(&[], &[], &[], false), ..crate::home::tests::home() };
        h.alarms.allow("clock", true);
        h.alarms.set("clock", &at(1, MONDAY + 60), MONDAY, UTC);
        assert!(h.ring_screen().is_none() && h.alarm_sheet().is_none());
        h.alarms_tick(MONDAY + 60);
        let says = |h: &Home, s: &str| h.ring_screen().is_some_and(|v| words(&v).contains(s));
        assert!(says(&h, "Tea"));
        h.pin_state = Some(pinproto::State { pin: true, locked: true, ..Default::default() });
        h.lock_now();
        assert!(!says(&h, "Tea") && says(&h, "Alarm"));
        h.alarm_tap(Tap::Stop, MONDAY + 61);
        assert!(h.ring_screen().is_none());
    }
}
