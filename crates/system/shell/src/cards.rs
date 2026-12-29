//! Home cards (D123, D140): what an app has to say on the home, as data the system checks and draws. No app code
//! runs for a card: the system counts its time, and lets it go at its end, whether the app is open or not.

use crate::home::{Home, Kind, Msg, Tile};
use style::{Radius, Role, TextRole};
use ui::{Cross, Drag, Main, Phase, Size, Spring, View, column, row, spacer, text};

/// Cards kept at most (one per app): past it the one changed longest ago goes.
pub const MAX: usize = 6;
/// A card's words are cut to this many characters.
const TITLE: usize = 48;
const TEXT: usize = 96;
/// A card stays a day at most.
const DAY: u64 = 86_400;
/// A card dragged sideways this far (units), or flicked this fast (units per second), is removed.
const AWAY: f32 = 110.0;
const FLICK: f32 = 500.0;
/// Card `i`'s key is this and its app's tile.
pub const CARD: u64 = 7000;
/// Where the shell keeps the cards, and how much of the file it reads.
pub const FILE: &str = "/data/lumen/shell/cards";
const FILE_MAX: u64 = 16 * 1024;

/// What a card counts, in seconds since 1970.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Count {
    #[default]
    None,
    Down(u64),
    Up(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// Whose it is ([`Tile::app`]).
    pub app: String,
    title: String,
    text: String,
    until: u64,
    count: Count,
    /// Percent done, with a bar.
    done: Option<u8>,
}

/// The cards, the newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cards {
    list: Vec<Card>,
    /// Apps whose card the owner removed: no new one until the app is opened again.
    away: Vec<String>,
    /// The card under a finger (its app's tile) and how far it is moved.
    push: Option<(usize, f32)>,
    /// The time its counts are drawn for.
    now: u64,
}

/// `s` without what could move or hide other words on the card (control characters, marks that turn the writing
/// direction), at most `max` characters.
pub(crate) fn clean(s: &str, max: usize) -> String {
    let turns =
        |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let s: String = s.chars().filter(|c| !turns(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.trim().chars().take(max).collect()
}

impl Card {
    /// The card in `m`, sent at `now` by `app`; None: it says there is none (no title, or its end is over).
    pub fn new(app: &str, m: &appproto::Card, now: u64) -> Option<Card> {
        let title = clean(&m.title, TITLE);
        if title.is_empty() || m.until <= now {
            return None;
        }
        let count = match m.count {
            1 => Count::Down(m.at),
            2 => Count::Up(m.at),
            _ => Count::None,
        };
        let done = m.progress.checked_sub(1).map(|p| p.min(100));
        let until = m.until.min(now.saturating_add(DAY));
        Some(Card { app: app.into(), title, text: clean(&m.text, TEXT), until, count, done })
    }

    /// The count's words at `now`, and whether they change every second.
    fn counted(&self, now: u64) -> Option<(String, bool)> {
        let s = match self.count {
            Count::None => return None,
            Count::Down(at) if at <= now => return Some(("Now".into(), false)),
            Count::Down(at) => at - now,
            Count::Up(at) => now.saturating_sub(at),
        };
        Some(match (s / 3600, s / 60 % 60, s % 60) {
            (0, m, s) => (format!("{m}:{s:02}"), true),
            (h, m, _) if h < 100 => (format!("{h} h {m:02}"), false),
            (h, ..) => (format!("{} days", h / 24), false),
        })
    }

    fn line(&self) -> String {
        let (kind, at) = match self.count {
            Count::None => (0, 0),
            Count::Down(at) => (1, at),
            Count::Up(at) => (2, at),
        };
        let done = self.done.map_or(0, |d| d + 1);
        format!("{}\t{}\t{kind}\t{at}\t{done}\t{}\t{}\t.\n", self.app, self.until, self.title, self.text)
    }

    /// A line of the file; None: not whole, or over.
    fn read(line: &str, now: u64) -> Option<Card> {
        let mut f = line.split('\t');
        let app = f.next().filter(|a| !a.is_empty())?;
        let (until, count, at, progress) =
            (f.next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()?.parse().ok()?);
        let (title, text) = (f.next()?.into(), f.next()?.into());
        (f.next() == Some(".")).then_some(())?;
        Card::new(app, &appproto::Card { title, text, until, count, at, progress }, now)
    }
}

impl Cards {
    /// The cards kept in the file's `bytes` that are not over.
    pub fn read(bytes: &[u8], now: u64) -> Cards {
        let words = String::from_utf8_lossy(bytes);
        Cards { list: words.lines().filter_map(|l| Card::read(l, now)).take(MAX).collect(), now, ..Default::default() }
    }

    pub fn load(now: u64) -> Cards {
        use std::io::Read;
        let mut bytes = vec![];
        // No file: no cards yet.
        let _ = std::fs::File::open(FILE).and_then(|f| f.take(FILE_MAX).read_to_end(&mut bytes));
        Cards::read(&bytes, now)
    }

    /// What the file holds for these cards. Cards of programs the shell started itself (dev) are not kept.
    pub fn saved(&self) -> String {
        self.list.iter().filter(|c| !c.app.starts_with("dev:")).map(Card::line).collect()
    }

    /// `app` says what its card is now. A card that changes keeps its place; a new one comes first.
    pub fn set(&mut self, app: &str, m: &appproto::Card, now: u64) {
        let card = Card::new(app, m, now);
        let at = self.list.iter().position(|c| c.app == app);
        match (card, at.and_then(|i| self.list.get_mut(i))) {
            (Some(c), Some(old)) => *old = c,
            (Some(c), None) if !self.away.iter().any(|a| a == app) => {
                self.list.insert(0, c);
                self.list.truncate(MAX);
            }
            (None, Some(_)) => self.list.retain(|c| c.app != app),
            _ => {}
        }
    }

    /// The owner opened `app`: it may show a card again.
    pub fn opened(&mut self, app: &str) {
        self.away.retain(|a| a != app);
    }

    /// The time is `now`: whether what the cards show changed.
    pub fn tick(&mut self, now: u64) -> bool {
        let same = self.list.iter().all(|c| c.until > now && c.counted(now) == c.counted(self.now));
        if same {
            return false;
        }
        self.list.retain(|c| c.until > now);
        self.now = now;
        true
    }

    /// Seconds until a card's words change or it ends, when that is within the minute after `now`.
    pub fn next_in(&self, now: u64) -> Option<u64> {
        let at = |t: u64| self.list.iter().any(|c| c.until <= t || c.counted(t) != c.counted(self.now));
        if self.list.is_empty() { None } else { (1..60).find(|s| at(now.saturating_add(*s))) }
    }
}

impl Tile {
    /// The name its app's card goes by; None: not an app.
    pub fn app(&self) -> Option<String> {
        match &self.kind {
            Kind::Installed(id) => Some(id.clone()),
            Kind::Program(_) => Some(format!("dev:{}", clean(&self.name, TITLE))),
            Kind::Demo | Kind::Settings => None,
        }
    }
}

impl Home {
    /// The app of `tile` sent a card.
    pub fn card(&mut self, tile: usize, m: &appproto::Card, now: u64) {
        if let Some(app) = self.tiles.get(tile).and_then(Tile::app) {
            self.cards_kept.set(&app, m, now);
        }
    }

    /// Whether the home is what the owner looks at (its counts go on).
    pub fn home_seen(&self) -> bool {
        self.open.is_none()
            && self.switcher.is_none()
            && self.settings.is_none()
            && self.lock.is_none()
            && self.first.is_none()
            && self.search.is_none()
    }

    pub(crate) fn card_drag(&mut self, tile: usize, d: Drag) {
        self.cards_kept.push = (d.phase != Phase::End).then_some((tile, d.dx));
        // Far enough, or flicked on the way it goes.
        let flicked = d.vx.abs() > FLICK && d.vx * d.dx > 0.0;
        if d.phase == Phase::End
            && (d.dx.abs() > AWAY || flicked)
            && let Some(app) = self.tiles.get(tile).and_then(Tile::app)
        {
            self.cards_kept.list.retain(|c| c.app != app);
            self.cards_kept.away.push(app);
            self.feel = Some(style::Motion::Spatial);
        }
    }

    /// The cards, for the home. One whose app is not in the library (uninstalled) is not shown.
    pub(crate) fn card_views(&self) -> Vec<View<Msg>> {
        let tile = |c: &Card| self.tiles.iter().position(|t| t.app().as_deref() == Some(&c.app));
        self.cards_kept.list.iter().filter_map(|c| Some(self.card_view(tile(c)?, c))).collect()
    }

    fn card_view(&self, tile: usize, c: &Card) -> View<Msg> {
        let n = &self.night;
        let dim = n.color(Role::OnGlassDim);
        let bright = n.color(Role::OnGlass);
        let mut top = vec![];
        if let Some(t) = self.tiles.get(tile) {
            top.push(self.small_icon(t, 22.0));
            // Always the app's own name, from the system: a card cannot pose as another app's.
            top.push(text(t.name.clone(), &self.semibold, n.text(TextRole::Label).size).color(dim));
        }
        let mut words = vec![
            row(top).cross(Cross::Center).spacing(8.0),
            text(c.title.clone(), &self.semibold, n.text(TextRole::BodyLarge).size).color(bright),
        ];
        if !c.text.is_empty() {
            words.push(text(c.text.clone(), &self.regular, n.text(TextRole::Label).size).color(dim));
        }
        let mut line = vec![column(words).spacing(4.0).grow(1.0)];
        if let Some((count, _)) = c.counted(self.cards_kept.now) {
            // A new second is there at once, in a place that does not change with its digits: a home that lies
            // still draws one frame for it, not a motion.
            let size = n.text(TextRole::Title).size;
            let count = text(count, &self.semibold, size).color(bright).align(ui::Align::End);
            line.push(count.width(Size::Fixed(size * 4.0)).spring(Spring::NONE));
        }
        let mut parts = vec![row(line).cross(Cross::Center).spacing(14.0)];
        if let Some(done) = c.done {
            let part = f32::from(done.max(2)) / 100.0;
            let accent = n.color(Role::Accent);
            let bar = row(vec![
                row(vec![]).height(Size::Fixed(6.0)).width(Size::Grow(part)).fill(accent, 3.0, 0.0),
                spacer().width(Size::Grow((1.0 - part).max(0.001))),
            ]);
            parts.push(bar.height(Size::Fixed(6.0)).fill([bright[0], bright[1], bright[2], 0.18], 3.0, 0.0));
        }
        let v = column(parts)
            .main(Main::Center)
            .spacing(12.0)
            .padding_each(22.0, 14.0, 22.0, 16.0)
            .glass(n.color(Role::GlassStrong), n.radius(Radius::Xl), style::GLASS[0], style::GLASS[1])
            .key(CARD + tile as u64)
            .on_tap(Msg::Open(tile))
            .on_drag_across(move |d| Msg::CardDrag(tile, d));
        match self.cards_kept.push {
            Some((t, dx)) if t == tile => {
                v.offset(dx, 0.0).opacity((1.0 - dx.abs() / 400.0).clamp(0.3, 1.0)).spring(Spring::NONE)
            }
            _ => v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{tests::home, tiles};

    fn msg(title: &str, until: u64) -> appproto::Card {
        appproto::Card { title: title.into(), until, ..Default::default() }
    }

    fn titles(c: &Cards) -> Vec<&str> {
        c.list.iter().map(|c| c.title.as_str()).collect()
    }

    #[test]
    fn one_card_per_app_cleaned_cut_and_at_most_a_day() {
        let mut c = Cards::default();
        c.set("a", &msg("  One\n\u{202e}two\u{0}  ", 1000 + 10 * DAY), 1000);
        c.set("b", &msg(&"é".repeat(500), 1100), 1000);
        assert_eq!(c.list[1].title, "One two");
        assert_eq!(c.list[1].until, 1000 + DAY);
        assert_eq!(c.list[0].title.chars().count(), TITLE);
        // Changed: in its place. Without a title, or over already: gone.
        c.set("a", &msg("Changed", 2000), 1000);
        assert_eq!(c.list[1].title, "Changed");
        c.set("a", &msg("", 2000), 1000);
        c.set("b", &msg("Late", 1000), 1000);
        assert!(c.list.is_empty());
        for i in 0..20 {
            c.set(&format!("app{i}"), &msg(&format!("{i}"), 2000), 1000);
        }
        assert_eq!(titles(&c), ["19", "18", "17", "16", "15", "14"]);
        // Whatever numbers come: no panic.
        for x in [0, 1, u64::MAX - 1, u64::MAX] {
            for (count, progress) in [(1, 255), (2, 1), (77, 0)] {
                let m =
                    appproto::Card { title: "x".into(), text: String::new(), until: u64::MAX, count, at: x, progress };
                c.set("z", &m, x);
                c.tick(u64::MAX - 1);
                let _ = (c.next_in(x), c.saved());
            }
        }
    }

    #[test]
    fn counts_change_only_when_their_words_do_and_a_card_goes_at_its_end() {
        let mut c = Cards::default();
        let down = |at| appproto::Card { count: 1, at, ..msg("Timer", at + 60) };
        c.set("a", &down(1000 + 7265), 1000);
        assert!(c.tick(1000));
        let words = |c: &Cards| c.list[0].counted(c.now).unwrap().0;
        assert_eq!((words(&c).as_str(), c.next_in(1000)), ("2 h 01", Some(6)));
        assert!(!c.tick(1004), "the same minute");
        assert!(c.tick(1006));
        assert_eq!(words(&c), "2 h 00");
        assert!(c.tick(8200) && c.next_in(8200) == Some(1));
        assert_eq!(words(&c), "1:05");
        assert!(c.tick(8265));
        assert_eq!((words(&c).as_str(), c.next_in(8265)), ("Now", None));
        assert!(!c.tick(8300));
        assert_eq!(c.next_in(8300), Some(25), "its end");
        assert!(c.tick(8325) && c.list.is_empty());
        assert!(!c.tick(8326));
    }

    #[test]
    fn kept_cards_come_back_and_a_torn_file_gives_only_whole_ones() {
        let mut c = Cards::default();
        let m = appproto::Card { text: "Room 4".into(), count: 2, at: 900, progress: 41, ..msg("Meeting", 5000) };
        c.set("org.a", &m, 1000);
        c.set("org.b", &msg("Over soon", 1500), 1000);
        c.set("dev:x", &msg("Dev", 5000), 1000);
        let file = c.saved();
        let back = Cards::read(file.as_bytes(), 1000);
        assert_eq!(back.list, c.list[1..], "all but the dev one, in order");
        assert_eq!(titles(&Cards::read(file.as_bytes(), 1500)), ["Meeting"]);
        for end in 0..file.len() {
            let part = Cards::read(&file.as_bytes()[..end], 1000);
            assert!(part.list.iter().all(|p| back.list.contains(p)), "{end}");
        }
        assert!(Cards::read(b"\xff\t\t\n\t9\t9\na\t-1\t0\t0\t0\tx\ty\t.\n", 0).list.is_empty());
    }

    /// Two apps with a card each, "B" first; their tiles.
    fn two() -> (Home, usize, usize) {
        let mut h = home();
        let apps: Vec<(String, String)> = ["A", "B"].iter().map(|n| (n.to_string(), "/x".to_string())).collect();
        h.tiles = tiles(&[], &apps, &[], false);
        let at = |n: &str| h.tiles.iter().position(|t| t.name == n).unwrap();
        let (a, b) = (at("A"), at("B"));
        h.card(a, &msg("From A", 5000), 1000);
        h.card(b, &msg("From B", 5000), 1000);
        (h, a, b)
    }

    #[test]
    fn a_card_swiped_away_stays_away_until_its_app_is_opened() {
        let (mut h, a, b) = two();
        let drag = |phase, dx, vx| Msg::CardDrag(b, Drag { phase, dx, dy: 0.0, vx, vy: 0.0 });
        h.update_msg(drag(Phase::Move, 60.0, 0.0));
        h.update_msg(drag(Phase::End, 60.0, -900.0));
        assert_eq!(titles(&h.cards_kept), ["From B", "From A"], "flicked back: it stays");
        h.update_msg(drag(Phase::End, -AWAY - 1.0, 0.0));
        assert_eq!(titles(&h.cards_kept), ["From A"]);
        h.card(b, &msg("Again", 5000), 1000);
        assert_eq!(titles(&h.cards_kept), ["From A"]);
        h.update_msg(Msg::Open(a));
        h.card(b, &msg("Again", 5000), 1000);
        assert_eq!(titles(&h.cards_kept), ["From A"], "another app was opened");
        h.update_msg(Msg::Open(b));
        h.card(b, &msg("Again", 5000), 1000);
        assert_eq!(titles(&h.cards_kept), ["Again", "From A"]);
        // An uninstalled app's card is not drawn.
        h.tiles.retain(|t| t.name != "A");
        assert_eq!(h.card_views().len(), 1);
    }

    #[test]
    fn a_second_that_passes_costs_a_frame_or_two_and_moves_nothing() {
        let (mut h, a, _) = two();
        h.width = 360.0;
        h.card(a, &appproto::Card { count: 1, at: 1300, ..msg("Timer", 5000) }, 1000);
        h.cards_kept.tick(1000);
        let mut ui = ui::Ui::new(h, [360.0, 780.0], 1.0, render::Mode::Beautiful);
        let mut at = 0;
        let mut frame = |ui: &mut ui::Ui<Home>| {
            at += 16_666_667;
            ui.frame(at)
        };
        for _ in 0..120 {
            frame(&mut ui);
        }
        // From 5:00 to 4:55: digits of other widths.
        for now in 1001..1012 {
            ui.with(|h| {
                h.cards_kept.tick(now);
            });
            let n = (0..60).take_while(|_| frame(&mut ui)).count();
            assert!(n <= 2, "{now}: {n} frames");
        }
    }

    #[test]
    fn a_finger_on_a_card_scrolls_the_home_up_and_moves_the_card_sideways() {
        let (mut h, _, b) = two();
        h.width = 360.0;
        let mut ui = ui::Ui::new(h, [360.0, 780.0], 1.0, render::Mode::Beautiful);
        for f in 0..60 {
            ui.frame(f * 16_666_667);
        }
        let r = ui.rect(CARD + b as u64).unwrap();
        assert!(r.h >= 48.0, "{r:?}");
        let at = |x: f32, y: f32| [input::Point { id: 1, x: r.x + 100.0 + x, y: r.y + 30.0 + y, pressure: 1.0 }];
        let mut t = 2_000_000_000;
        for i in 0..10 {
            ui.touch(t, &at(0.0, i as f32 * -6.0));
            t += 8_000_000;
        }
        assert!(ui.app.cards_kept.push.is_none());
        ui.touch(t, &[]);
        t += 2_000_000_000;
        for i in 0..30 {
            ui.touch(t, &at(i as f32 * 6.0, 0.0));
            t += 8_000_000;
        }
        assert!(ui.app.cards_kept.push.is_some_and(|p| p.0 == b && p.1 > 100.0));
        ui.touch(t, &[]);
        assert_eq!((titles(&ui.app.cards_kept), ui.app.open), (vec!["From A"], None));
    }
}
