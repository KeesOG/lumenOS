//! The open apps as cards (D139 (3)): the switcher and task manager. A push up from the foot of the screen that
//! pauses opens it. A card is the app's own window, smaller (the same view under the same key), so a window under
//! the finger settles into its card and a tapped card grows into its window. Dragged sideways the cards go by;
//! a card pushed up ends its app; one button ends all.

use crate::home::{Home, Msg};
use style::{Radius, Role, TextRole};
use ui::{Cross, Drag, Main, Phase, Size, Spring, View, column, row, spacer, text};

/// A card's size, as a share of the screen's.
pub const CARD: f32 = 0.66;
/// Between two cards (units).
const GAP: f32 = 18.0;
/// A card is ended when let go this far up (units), or flicked up this fast (units per second).
const LIFT: f32 = 130.0;
const FLICK: f32 = 500.0;
/// The cards lie this much above the middle (units), room for the button under them.
const RAISE: f32 = -14.0;
/// How far from the middle a waiting card lies (shares of the screen's width): outside it, its shadow too.
const PARK: f32 = 0.95;
/// Keys: the page behind the cards, the button, and card `i`'s touch cover.
pub const PAGE: u64 = 4700;
pub const END_ALL: u64 = 4701;
pub const COVER: u64 = 4800;
/// Key: the app's name over card `i`.
pub const NAME: u64 = 5800;

/// The switcher while it is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Switcher {
    /// The card in the middle, as a place in [`Home::cards`] (between two while dragged).
    pub at: f32,
    held: Option<Held>,
}

/// A finger moving a card up, or all of them sideways.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Up(usize, f32),
    Along(f32),
}

/// Tells when a window pushed up is held still: the finger has not moved for a moment, far enough from the foot
/// of the screen. (A finger that rests sends nothing, so the frame loop asks.)
#[derive(Clone, Copy, Debug, Default)]
pub struct Pause(Option<([f32; 2], u64)>);

impl Pause {
    const STILL: u64 = 180_000_000;
    const FAR: f32 = 50.0;
    /// A resting finger still wanders by this much (units).
    const JITTER: f32 = 4.0;

    /// The push now (`Home::push`) at `now`: `Some(0)`: it has paused; `Some(n)`: ask again in `n` nanoseconds.
    pub fn tick(&mut self, push: Option<(f32, f32)>, now: u64) -> Option<u64> {
        let Some((x, y)) = push.filter(|p| -p.1 >= Self::FAR) else {
            self.0 = None;
            return None;
        };
        match self.0 {
            Some(([x0, y0], since)) if (x - x0).hypot(y - y0) <= Self::JITTER => {
                Some(since.saturating_add(Self::STILL).saturating_sub(now))
            }
            _ => {
                self.0 = Some(([x, y], now));
                Some(Self::STILL)
            }
        }
    }
}

impl Home {
    /// The open apps' tiles, the one used longest ago first.
    pub fn cards(&self) -> Vec<usize> {
        let others = self.others.iter().map(|o| o.0).filter(|t| Some(*t) != self.open);
        others.chain(self.open).filter(|t| *t < self.tiles.len()).collect()
    }

    /// Opens the switcher at the newest app; with nothing open there is none.
    pub(crate) fn switch(&mut self) {
        self.push = None;
        let Some(last) = self.cards().len().checked_sub(1) else { return };
        self.search = None;
        self.switcher = Some(Switcher { at: last as f32, held: None });
        self.feel = Some(style::Motion::Spatial);
    }

    fn step(&self) -> f32 {
        self.width * CARD + GAP
    }

    pub(crate) fn switch_drag(&mut self, tile: usize, d: Drag) {
        let (last, step) = (self.cards().len().saturating_sub(1) as f32, self.step());
        let Some(s) = &mut self.switcher else { return };
        let held = *s.held.get_or_insert(if d.dy < 0.0 && -d.dy > d.dx.abs() {
            Held::Up(tile, 0.0)
        } else {
            Held::Along(s.at)
        });
        match (held, d.phase) {
            (Held::Up(..), Phase::End) => {
                s.held = None;
                if -d.dy > LIFT || d.vy < -FLICK {
                    self.end_app(tile);
                }
            }
            (Held::Up(t, _), _) => s.held = Some(Held::Up(t, d.dy.min(0.0))),
            (Held::Along(from), Phase::End) => {
                s.held = None;
                // On to the card the hand was heading for.
                s.at = (from - (d.dx + d.vx * 0.12) / step).round().clamp(0.0, last);
            }
            (Held::Along(from), _) => s.at = (from - d.dx / step).clamp(-0.3, last + 0.3),
        }
    }

    /// Ends the app of `tile`: its card goes, the main loop ends the process.
    pub(crate) fn end_app(&mut self, tile: usize) {
        self.taps += 1;
        self.feel = Some(style::Motion::Spatial);
        self.end_ask.push(tile);
        self.others.retain(|o| o.0 != tile);
        if self.open == Some(tile) {
            self.open = None;
        }
        let left = self.cards().len();
        match &mut self.switcher {
            Some(s) if left > 0 => s.at = s.at.min((left - 1) as f32),
            s => *s = None,
        }
    }

    pub(crate) fn end_all(&mut self) {
        for t in self.cards() {
            self.end_app(t);
        }
    }

    /// Which app a card is (D142): its installed name and icon, drawn by the system over the card, whatever title the
    /// app writes on its own page.
    fn who(&self, tile: usize) -> Option<View<Msg>> {
        let t = self.tiles.get(tile)?;
        let n = &self.night;
        let name = text(t.name.clone(), &self.semibold, n.text(TextRole::Body).size).color(n.color(Role::OnGlass));
        let who = row(vec![self.small_icon(t, 24.0), name]).cross(Cross::Center).spacing(8.0);
        // Right over the card's top edge, wherever that is on this screen.
        let over = column(vec![who]).main(Main::End).cross(Cross::Center).padding_each(0.0, 0.0, 0.0, 10.0);
        Some(
            column(vec![over.grow((1.0 - CARD) * 0.5), spacer().grow((1.0 + CARD) * 0.5)])
                .cross(Cross::Stretch)
                .grow(1.0),
        )
    }

    /// The button under the cards, or the same waiting under the screen's foot (`parked`).
    fn end_all_button(&self, parked: bool) -> View<Msg> {
        let n = &self.night;
        let button =
            row(vec![text("Close all", &self.semibold, n.text(TextRole::Body).size).color(n.color(Role::OnGlass))])
                .cross(Cross::Center)
                .padding_each(26.0, 0.0, 26.0, 0.0)
                .height(Size::Fixed(48.0))
                .glass(n.color(Role::GlassStrong), n.radius(Radius::Full), style::GLASS[0], style::GLASS[1])
                .key(END_ALL)
                .on_tap(Msg::SwitchEndAll)
                // (The button only: what it lies in is as big as the screen, and would keep every tap from the app.)
                .disabled(parked);
        let v =
            column(vec![spacer().grow(1.0), button]).cross(Cross::Center).padding_each(0.0, 0.0, 0.0, 26.0).grow(1.0);
        let v = v.key(END_ALL + 1);
        if parked { v.offset(0.0, 90.0) } else { v }
    }

    /// What the cards need besides the window in sight, waiting beside the screen, so that the frame that opens
    /// them paints nothing (as the quick panel waits, D133): the next cards, the button, and the names, unseen where
    /// they will stand. While an app is in sight always; on the home once a finger pushes (there an app's window
    /// grows out of its icon).
    pub(crate) fn switcher_parked(&self) -> Vec<View<Msg>> {
        let away = if self.open.is_some() { 1 } else { 0 };
        let next: Vec<usize> = self.others.iter().rev().map(|o| o.0).filter(|t| *t < self.tiles.len()).collect();
        if away == 0 && (next.is_empty() || self.push.is_none()) {
            return vec![];
        }
        let names = self.cards().into_iter().rev().take(3).enumerate().filter_map(|(n, tile)| {
            let who = self.who(tile)?.offset(-(n as f32) * self.step(), RAISE);
            Some(who.opacity(0.0).disabled(true).key(NAME + tile as u64))
        });
        let cards = next.into_iter().take(2 - away).enumerate().map(|(n, tile)| {
            // Just outside the left edge; the home's newest, which comes to the middle, outside the right one.
            let x = if n + away == 0 { PARK } else { -PARK };
            let mut card = self.window(tile, true).scale(CARD).offset(x * self.width, RAISE).disabled(true);
            // Not one with its icon while it waits: it neither grew out of it nor goes back into it.
            card.morph = None;
            card.spring(Spring::NONE)
        });
        cards.chain(names).chain([self.end_all_button(true)]).collect()
    }

    /// The switcher's layers, back to front: the windows as cards, then what takes the fingers.
    pub(crate) fn switcher_layers(&self, s: &Switcher) -> Vec<View<Msg>> {
        let mut windows = vec![];
        let mut covers = vec![spacer().grow(1.0).key(PAGE).on_tap(Msg::SwitchClose)];
        for (place, tile) in self.cards().into_iter().enumerate() {
            let away = place as f32 - s.at;
            // Cards well off the screen are not built.
            if away.abs() > 2.0 {
                continue;
            }
            let up = match s.held {
                Some(Held::Up(t, y)) if t == tile => y,
                _ => 0.0,
            };
            let (x, y) = (away * self.step(), RAISE + up);
            let still = |v: View<Msg>| if s.held.is_some() { v.spring(Spring::NONE) } else { v };
            let mut card = self.window(tile, true).scale(CARD).offset(x, y);
            if self.open != Some(tile) {
                // It lies where it lies: with its icon's mark a card that is new here flew out of the icon, and was
                // painted whole in the very frame the cards open in.
                card.morph = None;
            }
            windows.push(still(card));
            if let Some(who) = self.who(tile) {
                windows.push(still(who.offset(x, y).key(NAME + tile as u64)));
            }
            covers.push(
                spacer()
                    .grow(1.0)
                    .scale(CARD)
                    .offset(x, y)
                    .key(COVER + tile as u64)
                    .on_tap(Msg::Open(tile))
                    .on_drag(move |d| Msg::SwitchDrag(tile, d)),
            );
        }
        windows.into_iter().chain(covers).chain([self.end_all_button(false)]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{Kind, tests::home, tiles};

    fn drag(phase: Phase, dx: f32, dy: f32, vx: f32, vy: f32) -> Drag {
        Drag { phase, dx, dy, vx, vy }
    }

    /// Three apps, the last in sight.
    fn three() -> Home {
        let mut h = home();
        let apps: Vec<(String, String)> = ["A", "B", "C"].iter().map(|n| (n.to_string(), "/x".to_string())).collect();
        h.tiles = tiles(&[], &apps, &[], false);
        let app = |n: &str| h.tiles.iter().position(|t| t.name == n && matches!(t.kind, Kind::Program(_))).unwrap();
        let (a, b, c) = (app("A"), app("B"), app("C"));
        h.others = vec![(a, Default::default()), (b, Default::default())];
        h.open = Some(c);
        h
    }

    #[test]
    fn a_push_that_rests_far_enough_is_a_pause() {
        let mut p = Pause::default();
        let ms = 1_000_000;
        assert_eq!(p.tick(None, 0), None);
        assert_eq!(p.tick(Some((0.0, -20.0)), 0), None, "too near the foot");
        assert_eq!(p.tick(Some((0.0, -80.0)), 0), Some(180 * ms));
        assert_eq!(p.tick(Some((0.0, -120.0)), 100 * ms), Some(180 * ms), "still moving");
        assert_eq!(p.tick(Some((1.0, -122.0)), 200 * ms), Some(80 * ms));
        assert_eq!(p.tick(Some((1.0, -122.0)), 280 * ms), Some(0));
        assert_eq!(p.tick(None, 300 * ms), None);
        assert_eq!(p.tick(Some((1.0, -122.0)), 301 * ms), Some(180 * ms), "a new push starts anew");
    }

    #[test]
    fn a_pause_opens_the_cards_a_flick_goes_home_and_a_tap_goes_to_the_app() {
        let mut h = three();
        let (cards, c) = (h.cards(), h.open);
        h.update_msg(Msg::HomePush(drag(Phase::Move, 0.0, -100.0, 0.0, 0.0)));
        h.update_msg(Msg::PushPaused);
        assert_eq!(h.switcher.as_ref().map(|s| s.at), Some(2.0), "at the app that was in sight");
        assert!(h.push.is_none() && h.sky_seen());
        // The finger that opened it moves on and lifts: the cards stay; flicked up from there: home.
        h.update_msg(Msg::HomePush(drag(Phase::Move, 0.0, -160.0, 0.0, 0.0)));
        h.update_msg(Msg::HomePush(drag(Phase::End, 0.0, -160.0, 0.0, 0.0)));
        assert!(h.switcher.is_some() && h.open == c);
        h.update_msg(Msg::Open(cards[0]));
        assert_eq!((h.open, h.switcher.is_none()), (Some(cards[0]), true));
        h.update_msg(Msg::HomePush(drag(Phase::Move, 0.0, -100.0, 0.0, 0.0)));
        h.update_msg(Msg::PushPaused);
        h.update_msg(Msg::HomePush(drag(Phase::End, 0.0, -200.0, 0.0, -900.0)));
        assert_eq!((h.open, h.switcher.is_none()), (None, true));
    }

    #[test]
    fn cards_go_by_sideways_and_one_pushed_up_ends_its_app() {
        let mut h = three();
        let cards = h.cards();
        h.switch();
        let step = h.step();
        h.update_msg(Msg::SwitchDrag(cards[2], drag(Phase::Start, 10.0, 1.0, 0.0, 0.0)));
        h.update_msg(Msg::SwitchDrag(cards[2], drag(Phase::Move, step * 0.6, -300.0, 0.0, 0.0)));
        assert!((h.switcher.as_ref().unwrap().at - 1.4).abs() < 1e-3, "sideways it stays, whatever the height");
        h.update_msg(Msg::SwitchDrag(cards[2], drag(Phase::End, step * 0.6, 0.0, 0.0, 0.0)));
        assert_eq!(h.switcher.as_ref().unwrap().at, 1.0);
        // Far past the end: the last card.
        h.update_msg(Msg::SwitchDrag(cards[1], drag(Phase::End, -9000.0, 0.0, -9000.0, 0.0)));
        assert_eq!(h.switcher.as_ref().unwrap().at, 2.0);
        // Up a little: back. Up far: ended, and the cards that are left close up.
        h.update_msg(Msg::SwitchDrag(cards[2], drag(Phase::Start, 0.0, -10.0, 0.0, 0.0)));
        h.update_msg(Msg::SwitchDrag(cards[2], drag(Phase::End, 0.0, -40.0, 0.0, 0.0)));
        assert!(h.end_ask.is_empty());
        h.update_msg(Msg::SwitchDrag(cards[2], drag(Phase::Start, 0.0, -10.0, 0.0, 0.0)));
        h.update_msg(Msg::SwitchDrag(cards[2], drag(Phase::End, 0.0, -LIFT - 1.0, 0.0, 0.0)));
        assert_eq!((h.end_ask.clone(), h.open, h.cards()), (vec![cards[2]], None, cards[..2].to_vec()));
        assert_eq!(h.switcher.as_ref().unwrap().at, 1.0);
        h.update_msg(Msg::SwitchEndAll);
        assert_eq!((h.end_ask.len(), h.switcher.is_none(), h.cards().len()), (3, true, 0));
        // Nothing open: nothing to switch between.
        h.switch();
        assert!(h.switcher.is_none());
    }

    #[test]
    fn the_next_card_waits_outside_the_screen_and_takes_no_touch() {
        let mut h = three();
        h.width = 360.0;
        let (a, b) = (h.others[0].0, h.others[1].0);
        let mut ui = ui::Ui::new(h, [360.0, 780.0], 1.0, render::Mode::Beautiful);
        let mut at = 0;
        let mut go = |ui: &mut ui::Ui<Home>| {
            for _ in 0..60 {
                at += 16_666_667;
                ui.frame(at);
            }
        };
        go(&mut ui);
        let r = ui.rect(1000 + b as u64).expect("the next card is in the tree");
        assert!(r.x + r.w < 0.0, "{r:?}");
        assert!(ui.rect(1000 + a as u64).is_none(), "one is enough");
        assert!(ui.rect(END_ALL).is_some_and(|r| r.y >= 780.0));
        // On the home nothing waits until a finger pushes: a tapped app grows out of its icon.
        ui.with(|h| h.open = None);
        go(&mut ui);
        assert_eq!((ui.rect(1000 + b as u64), ui.rect(END_ALL)), (None, None));
        ui.with(|h| h.push = Some((0.0, -5.0)));
        go(&mut ui);
        assert!(ui.rect(1000 + b as u64).is_some_and(|r| r.x > 360.0));
        assert!(ui.rect(1000 + a as u64).is_some_and(|r| r.x + r.w < 0.0));
    }

    /// The frame that opens the cards finds the names over them painted: made in that frame they made it late.
    #[test]
    fn the_names_wait_unseen_where_they_will_stand() {
        for (from_home, apps) in [(false, 3), (false, 1), (true, 3)] {
            let mut h = three();
            h.width = 360.0;
            h.others.drain(..3 - apps);
            let cards = h.cards();
            if from_home {
                let c = h.open.take().unwrap();
                h.others.push((c, h.others[0].1.clone()));
                h.push = Some((0.0, -60.0));
            }
            let mut ui = ui::Ui::new(h, [360.0, 780.0], 1.0, render::Mode::Beautiful);
            let mut at = 0;
            let mut go = |ui: &mut ui::Ui<Home>| {
                for _ in 0..90 {
                    at += 16_666_667;
                    ui.frame(at);
                }
            };
            go(&mut ui);
            let places = |ui: &ui::Ui<Home>| -> Vec<_> {
                cards.iter().map(|t| ui.rect(NAME + *t as u64).map(|r| (r.x, r.y))).collect()
            };
            let waiting = places(&ui);
            assert!(waiting.iter().all(Option::is_some), "{from_home} {apps}: {waiting:?}");
            assert!(ui.rect(END_ALL).is_some_and(|r| r.y >= 780.0));
            ui.with(Home::switch);
            go(&mut ui);
            assert_eq!(places(&ui), waiting, "{from_home} {apps}");
        }
    }

    /// An app can write any title on its page; over its card stands who it is.
    #[test]
    fn a_card_says_which_app_it_is_right_over_its_top_edge() {
        let mut h = three();
        h.width = 360.0;
        let c = h.open.unwrap();
        h.switch();
        let mut ui = ui::Ui::new(h, [360.0, 780.0], 1.0, render::Mode::Beautiful);
        for i in 1..90 {
            ui.frame(i * 16_666_667);
        }
        let card = ui.rect(1000 + c as u64).unwrap();
        let named = ui.scene.layers().filter(|(_, l)| match l.paint() {
            render::Paint::Text { text, .. } => &**text == "C" && l.opacity > 0.9,
            _ => false,
        });
        let over = named.filter(|(_, l)| l.at[1] + l.size[1] <= card.y && l.at[1] > card.y - 60.0);
        assert!(over.count() >= 1, "{card:?}");
    }

    /// What waits beside the screen is not in the way of the app in sight.
    #[test]
    fn taps_reach_the_app_in_sight_and_its_home_bar_while_others_are_open() {
        let mut h = three();
        h.width = 360.0;
        // The app shows one view that fills it and takes taps.
        let c = h.open.unwrap();
        let mut t = crate::remote::Tree::new(1.0, c);
        let layout = appproto::Layout { id: 1, height_kind: 1, height: 500.0, cross: 3, ..Default::default() };
        for m in [
            appproto::Msg::Node(appproto::Node { id: 1, parent: 0, index: 0 }),
            appproto::Msg::Layout(layout),
            appproto::Msg::Tap(appproto::Tap { id: 1, tag: 7 }),
            appproto::Msg::Commit(appproto::Commit { frame: 1 }),
        ] {
            t.apply(m).unwrap();
        }
        h.remote = Some(t.shown());
        let mut ui = ui::Ui::new(h, [360.0, 780.0], 1.0, render::Mode::Beautiful);
        for f in 0..120 {
            ui.frame(f * 16_666_667);
        }
        let mut at = 3_000_000_000;
        let mut tap = |ui: &mut ui::Ui<Home>, r: render::Rect| {
            let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            ui.touch(at, &[input::Point { id: 1, x, y, pressure: 1.0 }]);
            ui.touch(at + 50_000_000, &[]);
            at += 1_000_000_000;
        };
        let r = ui.rect(crate::remote::key(c, 1)).unwrap();
        tap(&mut ui, r);
        assert_eq!(ui.app.outbox, [7]);
        let r = ui.rect(crate::home::HOME_BAR).unwrap();
        tap(&mut ui, r);
        assert_eq!(ui.app.open, None);
    }

    /// How long the toolkit takes for the frame in which an app's page is another one, and for one in which one word
    /// changed: `cargo test --release -p shell page_build -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn page_build_takes() {
        let mut h = three();
        h.width = 360.0;
        let c = h.open.unwrap();
        // Two pages of twenty rows, each a card with two lines and a button.
        let page = |p: u32, word: &str| {
            use appproto::{Fill, Label, Layout, Msg as M, Node, Tap};
            let mut t = crate::remote::Tree::new(2.0, c);
            let mut id = p * 1000 + 1;
            let mut add = |parent: u32, index: u32, axis: u8, words: Option<String>, card: bool| {
                id += 1;
                let l = Layout {
                    id,
                    axis,
                    cross: 3,
                    spacing: 4.0,
                    padding: vec![12.0, 8.0, 12.0, 8.0],
                    ..Default::default()
                };
                let mut ms = vec![M::Node(Node { id, parent, index }), M::Layout(l)];
                if card {
                    ms.push(M::Fill(Fill { id, color: 0x2030_40ff, radius: 18.0, ..Default::default() }));
                    ms.push(M::Tap(Tap { id, tag: id }));
                }
                if let Some(text) = words {
                    ms.push(M::Label(Label { id, size: 16.0, color: 0xffff_ffff, text, ..Default::default() }));
                }
                for m in ms {
                    t.apply(m).unwrap();
                }
                id
            };
            let root = add(0, 0, 0, None, false);
            for r in 0..20 {
                let card = add(root, r, 1, None, true);
                let lines = add(card, 0, 0, None, false);
                add(lines, 0, 0, Some(format!("Note {r} of {p}")), false);
                add(
                    lines,
                    1,
                    0,
                    Some(if r == 0 { word.into() } else { "What can be done with it".to_string() }),
                    false,
                );
                let button = add(card, 1, 0, None, true);
                add(button, 0, 0, Some("Open".into()), false);
            }
            t.apply(appproto::Msg::Commit(appproto::Commit { frame: 1 })).unwrap();
            t.shown()
        };
        let pages = [page(1, "a"), page(2, "a"), page(2, "b")];
        h.remote = Some(pages[0].clone());
        let mut ui = ui::Ui::new(h, [720.0, 1560.0], 2.0, render::Mode::Beautiful);
        let (mut at, mut took) = (0u64, [vec![], vec![]]);
        for n in 0..240usize {
            // First page, second, one word of it, back.
            let (to, kind) = [(0, 0), (1, 0), (2, 1), (1, 1)][n % 4];
            ui.with(|h| h.remote = Some(pages[to].clone()));
            at += 16_666_667;
            let from = std::time::Instant::now();
            ui.frame(at);
            took[kind].push(from.elapsed().as_secs_f64() * 1e6);
            for _ in 0..90 {
                at += 16_666_667;
                ui.frame(at);
            }
        }
        for (t, what) in took.iter_mut().zip(["another page", "one word"]) {
            t.sort_by(f64::total_cmp);
            println!("{what}: {:.0} us (middle), {:.0} us (9 in 10)", t[t.len() / 2], t[t.len() * 9 / 10]);
        }
    }

    #[test]
    fn a_card_takes_the_finger_where_it_is_drawn_and_the_app_in_it_gets_none() {
        let mut h = three();
        h.width = 360.0;
        let cards = h.cards();
        h.switch();
        let mut ui = ui::Ui::new(h, [360.0, 780.0], 1.0, render::Mode::Beautiful);
        for f in 0..120 {
            ui.frame(f * 16_666_667);
        }
        let r = ui.rect(COVER + cards[2] as u64).unwrap();
        assert!((r.w - 360.0 * CARD).abs() < 1.0 && (r.x + r.w * 0.5 - 180.0).abs() < 1.0, "{r:?}");
        // The card beside it shows at the edge; a tap there goes to that app.
        let mut t = 3_000_000_000;
        ui.touch(t, &[input::Point { id: 1, x: 12.0, y: 380.0, pressure: 1.0 }]);
        t += 50_000_000;
        ui.touch(t, &[]);
        assert_eq!((ui.app.open, ui.app.switcher.is_none()), (Some(cards[1]), true));
        assert!(ui.app.outbox.is_empty());
    }
}
