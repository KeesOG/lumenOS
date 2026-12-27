//! The open apps as cards (D139 (3)): the switcher and task manager. A push up from the foot of the screen that
//! pauses opens it. A card is the app's own window, smaller (the same view under the same key), so a window under
//! the finger settles into its card and a tapped card grows into its window. Dragged sideways the cards go by;
//! a card pushed up ends its app; one button ends all.

use crate::home::{Home, Msg};
use style::{Radius, Role, TextRole};
use ui::{Cross, Drag, Phase, Size, Spring, View, column, row, spacer, text};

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
    fn end_app(&mut self, tile: usize) {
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
    /// them paints nothing (as the quick panel waits, D133): the next cards and the button. While an app is in
    /// sight always; on the home once a finger pushes (there an app's window grows out of its icon).
    pub(crate) fn switcher_parked(&self) -> Vec<View<Msg>> {
        let away = if self.open.is_some() { 1 } else { 0 };
        let next: Vec<usize> = self.others.iter().rev().map(|o| o.0).filter(|t| *t < self.tiles.len()).collect();
        if next.is_empty() || (away == 0 && self.push.is_none()) {
            return vec![];
        }
        let cards = next.into_iter().take(2 - away).enumerate().map(|(n, tile)| {
            // Just outside the left edge; the home's newest, which comes to the middle, outside the right one.
            let x = if n + away == 0 { PARK } else { -PARK };
            let mut card = self.window(tile, true).scale(CARD).offset(x * self.width, RAISE).disabled(true);
            // Not one with its icon while it waits: it neither grew out of it nor goes back into it.
            card.morph = None;
            card.spring(Spring::NONE)
        });
        cards.chain([self.end_all_button(true)]).collect()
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
            windows.push(still(self.window(tile, true).scale(CARD).offset(x, y)));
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
