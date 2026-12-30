//! Lumen's UI toolkit (D32). An [`App`] describes its UI as a tree of [`View`]s from its state; [`Ui`] lays it out
//! (stacks), diffs it against the last tree into renderer layers (D30: only changed paints are repainted), moves every
//! change with springs, and turns touch into taps and drags that become the app's messages.
//!
//! In-process first (D32 (4)): the shell runs `Ui` itself; in M3 the same tree crosses the D9 protocol.

// The shell runs this: a panic here ends the shell (it starts again at the lock screen). Tests exempt (O9).
#![cfg_attr(not(test), deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used))]

mod flow;
pub mod gesture;
pub mod layout;
pub mod scroll;
pub mod spring;
pub mod view;

pub use gesture::{Gesture, Recogniser};
pub use spring::{Spring, Value};
pub use view::*;

use render::{FastMap as HashMap, FastSet};
use render::{LayerId, Mode, Paint, Rect, Scene};
use scroll::Scroller;
use std::rc::Rc;

/// An app: its state, the messages that change it, and the view of it.
pub trait App {
    type Msg: Clone;
    fn update(&mut self, msg: Self::Msg);
    fn view(&self) -> View<Self::Msg>;
    /// How strong shadows are, 0 to 1 (1: the renderer's own, made for dark pages; a light style asks for less).
    fn shade(&self) -> f32 {
        1.0
    }
    /// What the last message should feel like, if it made something land that the toolkit cannot see as a tap or a
    /// hold (a sheet let go past its mark): the motion token of what moves. Asked once after every message.
    fn feel(&mut self) -> Option<style::Motion> {
        None
    }
}

/// The layers a view may have, back to front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Role {
    Shadow,
    Fill,
    Pixels,
    Label,
}

/// One view after layout, as it should look (targets for its springs).
struct Item<M> {
    path: u64,
    key: Option<u64>,
    /// The view's frame centre and size after its ancestors' scales; its layers' scale.
    centre: [f32; 2],
    size: [f32; 2],
    scale: f32,
    opacity: f32,
    spring: Spring,
    fill: Option<Fill>,
    label: Option<(Label, Rect)>,
    pixels: Option<render::Pixels>,
    on_tap: Option<M>,
    on_hold: Option<M>,
    on_long: Option<M>,
    on_text: Option<view::OnText<M>>,
    on_grip: Option<view::OnGrip<M>>,
    part: Option<usize>,
    show: Option<u64>,
    near: Option<u64>,
    fold: Option<Folded>,
    on_drag: Option<OnDrag<M>>,
    across: bool,
    /// A scrolling view: how far past its foot it shows (pixels).
    spill: f32,
    /// A finger on it is not on what lies behind it.
    solid: bool,
    /// It, or what it is in, does not flow into other views ([`View::apart`]).
    apart: bool,
    /// Disabled, or inside a disabled view: takes no tap, hold or press, and stops them going further out.
    inert: bool,
    /// The things it stands for or is part of (D122), the outermost first.
    marks: Rc<[Mark]>,
    /// Paths of this view and its ancestors (a fling moves all of them).
    line: Rc<[u64]>,
    /// The scrolling view it is in (innermost), and the lazy list it is a row of (or inside a row of).
    under: Option<u64>,
    list: Option<u64>,
    /// A scrolling view: its axis (0: x, 1: y), how far it scrolls and its viewport length (pixels).
    scroll: Option<(usize, f32, f32)>,
}

/// A view that follows a scrolling one ([`View::fold`]), or is inside such a view: the scrolling view's path (0: none
/// beside it), the fixed point (pixels).
#[derive(Clone, Copy, PartialEq)]
struct Folded {
    fold: view::Fold,
    root: u64,
    page: u64,
    at: [f32; 2],
}

/// A view marked as a thing (D122): the thing's id, the view's path, and whether it opens like a box.
#[derive(Clone, Copy)]
struct Mark {
    id: u64,
    root: u64,
    unfold: bool,
}

/// A marked view as it is on screen: its centre and size, and the size of its letters if it is only words.
struct Marked {
    mark: Mark,
    key: Option<u64>,
    centre: [f32; 2],
    size: [f32; 2],
    letters: Option<f32>,
}

/// From a view's own place to the place of the other view of its id: `from` goes to `to`, all at `k` times its size.
#[derive(Clone, Copy)]
struct Way {
    mark: Mark,
    from: [f32; 2],
    to: [f32; 2],
    k: f32,
    /// Opening like a box: the box it opens from, and its own.
    boxes: Option<[Rect; 2]>,
}

impl Way {
    /// The way of the outermost thing in `marks` that comes or goes (`moves`) and has its other one in `other`.
    fn of(marks: &[Mark], moves: &dyn Fn(u64) -> bool, own: &[Marked], other: &[Marked]) -> Option<Way> {
        marks.iter().filter(|m| moves(m.root)).find_map(|m| {
            let a = own.iter().find(|x| x.mark.root == m.root)?;
            // (The same view in another place of the tree is not another one.)
            let another =
                |x: &&Marked| x.mark.id == m.id && x.mark.root != m.root && (x.key.is_none() || x.key != a.key);
            let b = other.iter().find(another)?;
            let k = if a.size[0] > 0.0 { b.size[0] / a.size[0] } else { return None };
            // Only the larger of the two moves: the small one (the icon) stays what it is.
            if !m.unfold {
                let way = Way { mark: *m, from: a.centre, to: b.centre, k, boxes: None };
                return (k.is_finite() && k > 0.0 && k < 1.0).then_some(way);
            }
            let k = match (a.letters, b.letters) {
                (Some(a), Some(b)) if a > 0.0 => b / a,
                _ if b.size[0] * b.size[1] < a.size[0] * a.size[1] => k.min(1.0),
                _ => return None,
            };
            let [ra, rb] = [a, b]
                .map(|x| Rect::new(x.centre[0] - x.size[0] * 0.5, x.centre[1] - x.size[1] * 0.5, x.size[0], x.size[1]));
            // Hung from the top left corner (both boxes scaled to one width have the same).
            let way = Way { mark: *m, from: [ra.x, ra.y], to: [rb.x, rb.y], k, boxes: Some([rb, ra]) };
            (k.is_finite() && k > 0.0 && k <= 1.0).then_some(way)
        })
    }
}

/// A scrolling view's state: where its content is, and its own frame moving with its springs (the clip).
struct Scrolling {
    s: Scroller,
    axis: usize,
    /// Centre x/y, width, height, how far past its foot it shows, scale: like a layer's.
    frame: [Value; 6],
    outer: Option<u64>,
    /// A lazy list: rows, row length (px), and the rows built [first, end).
    lazy: Option<(usize, f32, usize, usize)>,
}

/// What a moving finger moves: an app's draggable view (with its path), or a scrolling view (with the finger's
/// travel when the drag began: the content follows from there, no jump by the slop).
#[derive(Clone)]
enum Target<M> {
    App(OnDrag<M>, u64),
    Scroll(u64, Option<f32>),
    /// A grip in a text: that text's path, where the finger went down, and from there the middle of the grip's place.
    Grip(view::OnGrip<M>, u64, [f32; 2]),
}

/// What a layer is doing: its springs (centre x/y, width, height, opacity, scale). Labels don't animate their size
/// (it would re-wrap the text every frame); their width and height springs stay unused.
struct Live {
    id: LayerId,
    fold: Option<Folded>,
    v: [Value; 6],
    under: Option<u64>,
    list: Option<u64>,
    /// The group layer it fades in or out with (D35).
    group: Option<LayerId>,
    /// Removed with the scrolling view it was in: that view's last offset and clip, kept while it fades out.
    kept: Option<([f32; 2], Rect)>,
    /// Shrinking back into the thing it came from (D122): the frame it leaves, the frame it goes to, how much
    /// smaller that is, and its own scale when it left. Its kept offset and clip shrink with it.
    shrink: Option<([f32; 2], [f32; 2], f32, f32)>,
    /// Its opacity when it began to shrink.
    shrink_from: f32,
    /// Growing out of the thing it came from: how much smaller that is, and the scale it grows to. It is solid
    /// for most of the way (see [`solid`]), not see-through until it has arrived.
    grow: Option<(f32, f32)>,
    /// The card (or its shadow) of a view that opens like a box, with this group: not in the group's picture, it is
    /// the box itself, glass and round corners and all.
    boxed: Option<LayerId>,
    /// The opacity it goes to, once the box that opens (or closes) over it is ready to move: what a page replaces
    /// does not fade before the page is there.
    held: Option<(f32, Spring)>,
    /// How wide the words will be that are made ready for it ([`Fresh`]): its place is theirs already.
    wide: Option<f32>,
    /// It became another view's and is on its way there (D156).
    flows: bool,
    /// What it was seen in where that way began: the list it goes into does not cut it before it is there.
    seen_in: Rect,
}

/// The clip of something on its way from what was seen in `from` to a place in `to`, its box there `goes`: both and what lies
/// between them, each way in which `to` shows all of it in the end.
fn on_way(from: &Rect, to: &Rect, goes: &Rect) -> Rect {
    let both = from.union(to);
    let mut c = *to;
    if goes.x >= to.x - 1.0 && goes.x + goes.w <= to.x + to.w + 1.0 {
        (c.x, c.w) = (both.x, both.w);
    }
    if goes.y >= to.y - 1.0 && goes.y + goes.h <= to.y + to.h + 1.0 {
        (c.y, c.h) = (both.y, both.h);
    }
    c
}

/// Where words are held in their box, from its left (0) to its right (1).
fn share(p: &Paint) -> f32 {
    match p {
        Paint::Text { align: render::Align::Center, .. } => 0.5,
        Paint::Text { align: render::Align::End, .. } => 1.0,
        _ => 0.0,
    }
}

/// The corner of words of size `own` in the place of others of size `size` with their corner at `at`.
fn beside(at: [f32; 2], size: [f32; 2], own: [f32; 2], share: f32) -> [f32; 2] {
    [at[0] + (size[0] - own[0]) * share, at[1] + (size[1] - own[1]) * 0.5]
}

/// How solid a view is that grows out of (or shrinks into) a thing `k` times its size, at `r` of its full size:
/// see-through only over the first third of the way from the small end, so the page reads as a page while it
/// moves and never lies half-seen over the home.
fn solid(r: f32, k: f32) -> f32 {
    if k >= 1.0 {
        return 1.0;
    }
    ((r - k) / ((1.0 - k) * 0.33)).clamp(0.0, 1.0)
}

/// How the light glides to each new reading: quick and without overshoot (a light swinging past where the phone
/// points would look wrong).
const LIGHT_SPRING: Spring = Spring { response: 0.18, damping: 1.0 };

/// Where a shadow of blur `blur` sits from its card's centre under `light` (where the light comes from): away from
/// it, as far as 0.6 of the blur for the light of a scene nobody tilts (from above), more when the light is low.
fn drop(light: [f32; 2], blur: f32) -> [f32; 2] {
    let k = 0.6 * blur / -render::LIGHT[1];
    [-light[0] * k, -light[1] * k]
}

fn shadow_blur(p: &Paint) -> f32 {
    if let Paint::Shadow { blur, .. } = p { *blur } else { 0.0 }
}

/// A subtree arriving or leaving, faded as one layer (D35): its layers are drawn into the group's cache and the
/// group is composed at the subtree's opacity, so the window under a row never shows through it and one layer is
/// composed instead of all of them.
struct Group {
    id: LayerId,
    /// The subtree's root view.
    root: u64,
    /// The opacity of the whole subtree, from 0 (arriving) or 1 (leaving) to `to`.
    fade: Value,
    to: f32,
    spring: Spring,
    /// 0: made this frame (its members are painted); 1: its cache is painted, still at its first opacity (a frame
    /// ahead of showing it); 2: fading.
    stage: u8,
    /// Leaving: its layers go with it when it has faded out.
    leaving: bool,
    /// Faded in, it stays whole (composed as one layer, its members not) until something in it changes: then it
    /// splits into its members, which shows the same pixels (at once if it holds glass, which a group cannot show).
    /// What it held when it came to rest, and the light its cards' rims were drawn under (if it holds lit ones: their
    /// light does not turn inside a picture).
    rest: Option<(u64, [f32; 2])>,
    /// The renderer is still painting it ahead (D36): it stays hidden, its fade not started.
    /// The user has just asked for it and the screen stands still for it (a box that opens, a menu at a row): its
    /// picture is made at once, and the fades that belong with it wait for it.
    asked: bool,
    waiting: bool,
    /// Carried as one picture out of or into the thing it stands for (D122), in place of fading where it is.
    morph: Option<Carried>,
}

/// A group's way between the small thing and its own place: from `k` times its size there (fade 0) to its own
/// here (fade 1), every point of it on a straight line.
#[derive(Clone, Copy)]
struct Carried {
    way: Way,
    /// The group's box at its own place, once its picture is painted (it is not worked out again on the way:
    /// off the screen's edge the picture would be cut and painted anew).
    rest: Option<Rect>,
    /// How far its members and the group are moved together in this frame, and its size (1: its own).
    shift: [f32; 2],
    r: f32,
}

impl Carried {
    fn new(way: Way) -> Carried {
        Carried { way, rest: None, shift: [0.0; 2], r: 1.0 }
    }

    /// The box at `p` of the way, for one that opens like a box.
    fn open(&self, p: f32) -> Option<Rect> {
        let [a, b] = self.way.boxes?;
        let at = |a: f32, b: f32| a + (b - a) * p;
        Some(Rect::new(at(a.x, b.x), at(a.y, b.y), at(a.w, b.w), at(a.h, b.h)))
    }
}

/// How solid a box is at `p` of its way: as [`solid`], see-through only over the first third.
fn opened(p: f32) -> f32 {
    (p / 0.33).clamp(0.0, 1.0)
}

impl Group {
    /// The fade was started and is over: at rest, or within a hundredth of where it goes. The eye sees no step that small, and a
    /// spring takes a second or more to come to rest from there: glass, which shows as a stand-in while its
    /// group fades, waited that long to become glass (its lit edge came late after every change of page).
    fn faded(&self, t: f64) -> bool {
        // A picture growing to its place is there only within half a pixel: it splits into its layers then,
        // and a hundredth short would show as a step.
        if self.morph.is_some() && !self.leaving {
            // (Past its place counts as there: the picture never grows beyond its own size, so while its spring
            // swings past and back nothing moves, and the panes would wait a quarter of a second to be glass.)
            return self.stage == 2 && (self.fade.settled(t) || self.fade.at(t).0 > self.to - 0.0005);
        }
        self.stage == 2 && (self.fade.settled(t) || (self.fade.at(t).0 - self.to).abs() < 0.01)
    }
}

/// A colour change in flight (D32 (3)): the layer in its new colour, and the layer it was (its old paint, still
/// in its cache) right over it, following it exactly and fading out. A card's or text's pixels are linear in its
/// colour, so the two together show the colour between them; nothing is repainted while it moves (D30).
struct Ghost {
    id: LayerId,
    /// The old words, where the new ones say something else: they turn into them, in size too.
    words: bool,
    /// How much of the old colour shows, 1 to 0.
    fade: Value,
}

/// A colour change being made ready (D36): the new paint in a hidden layer of its own under the layer it will
/// replace, painted ahead within the renderer's budget while the old one still shows. When every one is painted
/// they take their layers' places in one frame that paints nothing, and the old layers fade out over them as
/// [`Ghost`]s. So a change of every colour on the screen at once (the user switches the style) costs no frame
/// its time: before this, each layer was painted twice in the frame of the change.
struct Fresh {
    id: LayerId,
    /// The spring of the fade to come.
    spring: Spring,
    /// Frames since it was made or its paint last changed: it has been through the renderer once at 1.
    age: u32,
    /// Its colour changed again before it was ever shown.
    passed: bool,
    /// The renderer has not painted it yet ([`Ui::waiting`]).
    waiting: bool,
    /// Of something that became another (D156): shown as soon as all of these are painted, not with the others.
    alone: bool,
}

/// A paint's colour, if it is one a change can animate (cards and text).
fn color_of(p: &Paint) -> Option<[f32; 4]> {
    match p {
        Paint::Card { color, .. }
        | Paint::Wash { color }
        | Paint::Text { color, .. }
        | Paint::Glass { tint: color, .. } => Some(*color),
        _ => None,
    }
}

/// The paint with another colour.
fn with_color(p: &Paint, c: [f32; 4]) -> Paint {
    let mut p = p.clone();
    if let Paint::Card { color, .. }
    | Paint::Wash { color }
    | Paint::Text { color, .. }
    | Paint::Glass { tint: color, .. } = &mut p
    {
        *color = c;
    }
    p
}

pub struct Ui<A: App> {
    pub app: A,
    pub scene: Scene,
    /// Pixels per unit.
    pub unit: f32,
    size: [f32; 2],
    items: Vec<Item<A::Msg>>,
    live: HashMap<(u64, Role), Live>,
    /// Layers of removed views fading out, on top; dropped once invisible.
    dying: Vec<(Role, Live)>,
    groups: Vec<Group>,
    /// Since when a box waits for its picture, and how long the last one did (ms).
    box_since: Option<f64>,
    box_waited: Option<f32>,
    /// The renderer has layers left to paint ahead ([`Ui::waiting`]).
    waits: bool,
    order: Vec<LayerId>,
    dirty: bool,
    built: bool,
    /// The last frame moved something (the frame after it must be drawn too: it settles).
    moved: bool,
    /// The scene's light on its way to the last one measured ([`Ui::set_light`]): x and y, drawn every frame.
    light: [Value; 2],
    gestures: Recogniser,
    /// What the leading finger is on: its tap message, its drag handler and that view's path.
    tap: Option<A::Msg>,
    drag: Option<Target<A::Msg>>,
    /// What it moves instead when the drag starts up or down and `drag` takes only sideways ones.
    else_drag: Option<Target<A::Msg>>,
    /// Scrolling views by path, outer before inner; the one a finger holds still.
    scrolls: HashMap<u64, Scrolling>,
    scroll_order: Vec<u64>,
    held: Option<u64>,
    /// A finger moved a scrolling view since the last frame.
    scrolled: bool,
    /// Text measured by recent layouts.
    pub texts: layout::Texts,
    /// A released drag's velocity (px/s) for the view it moved, applied when the new tree is diffed.
    fling: Option<(u64, f32, f32)>,
    /// The latest time seen (s), for springs started by input.
    now: f64,
    /// The view a finger presses (its path), from when it shows pressed (s), and whether it does yet.
    press: Option<(u64, f64, bool)>,
    /// Living type (D127): the weight each text view with one is at, by its path.
    weights: HashMap<u64, Value>,
    /// The view a finger drags (its path): drawn over the others, with what it holds, until it is back at rest.
    lifted: Option<u64>,
    /// The view a finger drags now (path, from the drag's start to its end): it and what it holds follow the
    /// finger exactly, no spring (a spring trails the finger); let go, they settle on their springs.
    dragging: Option<u64>,
    /// A finger is down and moving (a drag of any kind: a view's own, a list's scroll), from the drag's start
    /// to its end.
    following: bool,
    /// How far the drag under way has gone (pixels since down).
    pulled_to: Option<(f32, f32)>,
    /// Colour changes in flight, by the layer they belong to.
    ghosts: HashMap<(u64, Role), Ghost>,
    /// Colour changes being made ready, by the layer they will replace.
    fresh: HashMap<(u64, Role), Fresh>,
    /// What a resting finger sends ([`View::on_hold`]), when next (s), and whether it has sent it yet.
    hold: Option<(A::Msg, f64, bool)>,
    /// What was asked to be in sight, with its number then ([`View::show`]).
    shown: Vec<(u64, u64)>,
    /// What a long press sends ([`View::on_long`]), and when (s).
    long: Option<(A::Msg, f64)>,
    /// What has happened since [`Ui::take_feel`] that is felt (D124): the heaviest of it.
    feel: Option<style::Motion>,
}

/// Press feedback: a pressed view sinks in by this much on each side (units), at most [`PRESS_MOST`] of its size, so
/// a tile shrinks visibly and a whole window barely. Only its layers' scale changes: nothing is repainted (D30).
const PRESS_IN: f32 = 2.0;
const PRESS_MOST: f32 = 0.04;
/// Only views up to this share of the screen sink (controls: a tile, a row, a button). A surface (a whole window)
/// would barely show it, yet every frame of its press would redraw the screen.
const PRESS_AREA: f32 = 0.25;
/// Where a finger could also start scrolling, the press shows only once it has stayed this long (s) without
/// dragging, so a scroll does not flash every row it starts on.
const PRESS_WAIT: f64 = 0.09;

/// The scale a view of `w` x `h` pixels has while pressed.
fn pressed_scale(w: f32, h: f32, unit: f32) -> f32 {
    1.0 - (2.0 * PRESS_IN * unit / w.max(h).max(1.0)).min(PRESS_MOST)
}

fn mix(h: u64, k: u64) -> u64 {
    // FNV-1a over the 8 bytes of k, from h.
    let mut h = h ^ 0xcbf2_9ce4_8422_2325;
    for b in k.to_le_bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl<A: App> Ui<A> {
    /// `size` in pixels; `unit` pixels per unit (from the display's density, read by the caller).
    pub fn new(app: A, size: [f32; 2], unit: f32, mode: Mode) -> Ui<A> {
        let mut scene = Scene::new(mode);
        scene.unit = unit;
        Ui {
            app,
            scene,
            unit,
            size,
            items: vec![],
            live: HashMap::default(),
            dying: vec![],
            groups: vec![],
            box_since: None,
            box_waited: None,
            waits: false,
            order: vec![],
            dirty: true,
            built: false,
            moved: false,
            light: render::LIGHT.map(Value::new),
            gestures: Recogniser::new(8.0 * unit),
            tap: None,
            drag: None,
            else_drag: None,
            scrolls: HashMap::default(),
            scroll_order: vec![],
            held: None,
            scrolled: false,
            texts: layout::Texts::default(),
            fling: None,
            now: 0.0,
            press: None,
            weights: HashMap::default(),
            lifted: None,
            dragging: None,
            following: false,
            pulled_to: None,
            ghosts: HashMap::default(),
            fresh: HashMap::default(),
            hold: None,
            shown: vec![],
            long: None,
            feel: None,
        }
    }

    /// What the hand should feel now (D124), once: the motion token of the heaviest thing that happened since the
    /// last call (a control tapped, a hold that took, what the app said landed). The caller plays its pulse.
    pub fn take_feel(&mut self) -> Option<style::Motion> {
        self.feel.take()
    }

    fn felt(&mut self, m: style::Motion) {
        // Motion's spatial tokens are in order of weight.
        self.feel = Some(self.feel.map_or(m, |was| if (m as usize) > (was as usize) { m } else { was }));
    }

    /// How far the scrolling view with `key` is scrolled at its latest time (pixels), if it is in the tree.
    pub fn scrolled(&self, key: u64) -> Option<f32> {
        let it = self.items.iter().find(|it| it.key == Some(key) && it.scroll.is_some())?;
        Some(self.scrolls.get(&it.path)?.s.at(self.now).0)
    }

    /// Each scrolling view's offset for what is in it (pixels; whole ones at rest, [`scroll`]) and its clip on screen, at `t`.
    fn scroll_fx(&self, t: f64) -> HashMap<u64, ([f32; 2], Rect)> {
        let mut fx: HashMap<u64, ([f32; 2], Rect)> = HashMap::default();
        for p in &self.scroll_order {
            let Some(s) = self.scrolls.get(p) else { continue };
            let outer = s.outer.and_then(|o| fx.get(&o).copied());
            let o0 = outer.map_or([0.0; 2], |o| o.0);
            let [cx, cy, w, h, past, k] = s.frame.map(|v| v.at(t).0);
            let r = Rect::new(cx - w * k * 0.5 + o0[0], cy - h * k * 0.5 + o0[1], w * k, (h + past) * k);
            let clip = outer.map_or(r, |o| o.1.intersect(&r));
            let mut o = o0;
            *along_mut(&mut o, s.axis) -= s.s.at(t).0 * k;
            fx.insert(*p, (o, clip));
        }
        fx
    }

    /// Tells the toolkit which hidden layers the renderer has not made ready yet ([`render::Renderer::waiting`],
    /// after each frame drawn): a group's fade and a colour change wait until theirs are (D36).
    pub fn waiting(&mut self, layers: &[LayerId]) {
        self.waits = !layers.is_empty();
        for g in &mut self.groups {
            g.waiting = layers.contains(&g.id);
        }
        for f in self.fresh.values_mut() {
            f.waiting = layers.contains(&f.id);
        }
    }

    /// Colour changes made ready take their layers' places, all in one frame, once every one is painted (and has
    /// been through the renderer at all): the old layers stay over them and fade out.
    fn swap_fresh(&mut self, t: f64) {
        let ready = |f: &Fresh| f.age >= 1 && !f.waiting;
        // (Those of one kind together: words that turned as each was ready did so one by one down the page.)
        let all = |alone: bool| self.fresh.values().all(|f| f.alone != alone || ready(f));
        let done = [all(false), all(true)];
        let now: Vec<_> =
            self.fresh.iter().filter(|(_, f)| if f.alone { done[1] } else { done[0] }).map(|(k, _)| *k).collect();
        for key in now {
            let Some(f) = self.fresh.remove(&key) else { continue };
            let Some(l) = self.live.get_mut(&key) else {
                self.scene.remove(f.id);
                continue;
            };
            let old = std::mem::replace(&mut l.id, f.id);
            l.wide = None;
            // A change still fading when the next one lands ends there: one old layer fades at a time.
            if let Some(g) = self.ghosts.remove(&key) {
                self.scene.remove(g.id);
                self.order.retain(|id| *id != g.id);
            }
            let mut fade = Value::new(1.0);
            fade.retarget(0.0, f.spring, t);
            let said = |id: LayerId| match self.scene.get(id).map(|l| l.paint()) {
                Some(Paint::Text { text, .. }) => Some(text.clone()),
                _ => None,
            };
            self.ghosts.insert(key, Ghost { id: old, words: said(old) != said(f.id), fade });
        }
    }

    /// The layer of a view that leaves becomes that of one that comes: from here on it is that one's, where it is seen
    /// (`shift`: from the old one's scrolled content to the new one's) and as fast as it moves. Whether it did.
    fn hand_over(&mut self, from: (u64, Role), to: (u64, Role), shift: [f32; 2], t: f64) -> bool {
        let busy = |g: LayerId| self.groups.iter().any(|x| x.id == g && !(x.faded(t) && !x.leaving));
        let Some(l) = self.live.get(&from) else { return false };
        // (Still in the picture of something that comes or goes: it is shown by that.)
        if l.group.or(l.boxed).is_some_and(busy) || l.shrink.is_some() || self.live.contains_key(&to) {
            return false;
        }
        let Some(mut l) = self.live.remove(&from) else { return false };
        (l.group, l.boxed, l.grow, l.kept, l.flows) = (None, None, None, None, true);
        let all = Rect::new(0.0, 0.0, self.size[0], self.size[1]);
        l.seen_in = self.scene.get(l.id).and_then(|x| x.clip).unwrap_or(all);
        for (v, d) in l.v.iter_mut().zip(shift) {
            v.shift(d);
        }
        let ghost = self.ghosts.remove(&from);
        let fresh = self.fresh.remove(&from);
        let ids = [Some(l.id), ghost.as_ref().map(|g| g.id), fresh.as_ref().map(|f| f.id)];
        for id in ids.into_iter().flatten() {
            if let Some(layer) = self.scene.place(id) {
                layer.group = None;
            }
        }
        self.live.insert(to, l);
        ghost.map(|g| self.ghosts.insert(to, g));
        fresh.map(|f| self.fresh.insert(to, f));
        true
    }

    /// Keeps each colour change in the making exactly under the layer it will replace, hidden.
    fn place_fresh(&mut self) {
        for (k, f) in &self.fresh {
            let owner = self.live.get(k).and_then(|l| self.scene.get(l.id));
            let Some(o) = owner.map(|o| (o.at, o.size, o.scale, o.clip)) else { continue };
            let Some(layer) = self.scene.place(f.id) else { continue };
            (layer.at, layer.scale, layer.opacity, layer.clip) = (o.0, o.2, 0.0, o.3);
            layer.glides = f.alone;
            if k.1 == Role::Label {
                layer.at = beside(layer.at, o.1, layer.size, share(layer.paint()));
                continue;
            }
            self.scene.resize(f.id, o.1);
        }
        for f in self.fresh.values_mut() {
            f.age = f.age.saturating_add(1);
        }
    }

    /// The finger lets go of what it pressed (a rebuild springs it back).
    fn release(&mut self) {
        let shown = self.press.take().is_some_and(|(_, _, shown)| shown);
        self.dirty |= shown;
    }

    /// The finger that held a scrolling view still has gone (a tap, or a drag of something else).
    fn let_go(&mut self) {
        if let Some(s) = self.held.take().and_then(|p| self.scrolls.get_mut(&p)) {
            s.s.release(0.0, self.now);
            self.scrolled = true;
        }
    }

    /// The app's state, to read.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// Changes the app's state from outside (a clock ticking); the view is rebuilt on the next frame.
    pub fn with(&mut self, f: impl FnOnce(&mut A)) {
        f(&mut self.app);
        self.dirty = true;
    }

    /// Whether the view with `key` is at rest: in the tree, its layers and those of the views it is in where they are
    /// going (not moving, scaling or fading), and not in a subtree fading in or out (D35). Content that changes every
    /// frame (an app's own surface, D65) changes only then: in motion, each new frame would be drawn with everything
    /// around it (a window still settling does not hide what is under it). A change of state not built yet (a tap
    /// that closes the window) may start motion, so it is not rest either.
    pub fn at_rest(&self, key: u64) -> bool {
        if self.dirty {
            return false;
        }
        let Some(it) = self.items.iter().find(|it| it.key == Some(key)) else { return false };
        let t = self.now;
        self.live.iter().filter(|((p, _), _)| it.line.contains(p)).all(|(_, l)| l.v.iter().all(|v| v.settled(t)))
            && !self.groups.iter().any(|g| g.rest.is_none() && it.line.contains(&g.root))
    }

    /// Whether views taken out of the tree are still on screen, on their way out (fading, or shrinking back into
    /// what they came from), or a change of state has yet to be built. What they show must stay alive that long.
    pub fn leaving(&self) -> bool {
        self.dirty || !self.dying.is_empty()
    }

    /// Where the view with `key` will be on screen (its target frame), if it is in the tree.
    pub fn rect(&self, key: u64) -> Option<Rect> {
        let it = self.items.iter().find(|it| it.key == Some(key))?;
        let (w, h) = (it.size[0] * it.scale, it.size[1] * it.scale);
        Some(Rect::new(it.centre[0] - w * 0.5, it.centre[1] - h * 0.5, w, h))
    }

    /// Where the view with `key` shows now: its target frame, moved by what it scrolls in.
    fn seen(&self, it: &Item<A::Msg>) -> Rect {
        let o = it.under.and_then(|p| self.scroll_fx(self.now).get(&p).map(|f| f.0)).unwrap_or([0.0; 2]);
        let (w, h) = (it.size[0] * it.scale, it.size[1] * it.scale);
        Rect::new(it.centre[0] - w * 0.5 + o[0], it.centre[1] - h * 0.5 + o[1], w, h)
    }

    /// The byte of the text of `it` that a finger at (x, y) on the screen means; of a text in parts, held by `it` or with
    /// `it` one of them, the byte of the whole.
    fn char_in(&self, it: &Item<A::Msg>, x: f32, y: f32) -> usize {
        let above = |it: &Item<A::Msg>| it.line.iter().rev().nth(1).copied();
        let whole = if it.part.is_some() { above(it) } else { it.label.is_none().then_some(it.path) };
        let Some(whole) = whole else { return self.char_of(it, x, y) };
        let mut parts = self.items.iter().filter(|p| p.part.is_some() && above(p) == Some(whole));
        // The last that starts over the finger, else the first.
        let Some(mut part) = parts.next() else { return 0 };
        for p in parts.take_while(|p| self.seen(p).y <= y) {
            part = p;
        }
        part.part.unwrap_or(0).saturating_add(self.char_of(part, x, y))
    }

    fn char_of(&self, it: &Item<A::Msg>, x: f32, y: f32) -> usize {
        let Some((label, r)) = it.label.as_ref() else { return 0 };
        let (on, k) = (self.seen(it), it.scale.max(0.01));
        // (The text's own box in the view: its padding.)
        let (x, y) = ((x - on.x) / k - r.x - it.size[0] * 0.5, (y - on.y) / k - r.y - it.size[1] * 0.5);
        let lay = text::layout(&label.font.0, &label.text, label.size * self.unit, r.w);
        let n = (y / lay.line_height.max(1.0)).max(0.0) as usize;
        let line = lay.lines.get(n.min(lay.lines.len().saturating_sub(1)));
        lay.at(x - line.map_or(0.0, |l| layout::lead(label.align, l.width, r.w)), y)
    }

    /// The text a grip is in, and where the middle of the grip's place in it is from the finger at (x, y).
    fn gripped(&self, it: &Item<A::Msg>, x: f32, y: f32) -> Option<(u64, [f32; 2])> {
        let of = |p: &u64| self.items.iter().find(|i| i.path == *p);
        let n = it.line.iter().rposition(|p| of(p).is_some_and(|i| i.label.is_some()))?;
        let place = self.seen(it.line.get(n + 1).and_then(of)?);
        Some((*it.line.get(n)?, [place.x + place.w * 0.5 - x, place.y + place.h * 0.5 - y]))
    }

    /// Scrolls what `items` ask to be kept in sight to where it shows.
    fn keep_in_sight(&mut self, items: &[Item<A::Msg>], t: f64) {
        let mut shown = vec![];
        for it in items {
            let Some(n) = it.show else { continue };
            shown.push((it.path, n));
            if self.shown.contains(&(it.path, n)) {
                continue;
            }
            let Some(page) = it.under.and_then(|p| items.iter().find(|i| i.path == p)) else { continue };
            let Some(s) = self.scrolls.get_mut(&page.path).filter(|s| s.axis == 1) else { continue };
            // Where it is in the content, with some room above and below; its top wins where both do not fit.
            let (half, edge) = (it.size[1] * it.scale * 0.5 + SIGHT * self.unit, page.size[1] * page.scale * 0.5);
            let mid = it.centre[1] - (page.centre[1] - edge);
            let at = s.s.at(t).0;
            let to = at.max(mid + half - edge * 2.0).min(mid - half).clamp(0.0, s.s.max);
            if (to - at).abs() >= 1.0 {
                s.s.go(to, t);
                self.scrolled = true;
            }
        }
        self.shown = shown;
    }

    /// A finger is down and moving: what is drawn follows it, and a frame is the better the later it starts
    /// (it shows the finger nearer to where it is). Not so for a finger that only presses, or for motion nobody
    /// holds: the frame after a tap may build a whole page.
    pub fn following(&self) -> bool {
        self.following
    }

    /// Sends the app a message; the view is rebuilt on the next frame.
    pub fn send(&mut self, m: A::Msg) {
        self.app.update(m);
        if let Some(m) = self.app.feel().filter(|m| m.is_spatial()) {
            self.felt(m);
        }
        self.dirty = true;
    }

    /// Fingers down now at `time_ns` (CLOCK_MONOTONIC, as frames).
    pub fn touch(&mut self, time_ns: u64, points: &[input::Point]) {
        self.now = self.now.max(time_ns as f64 / 1e9);
        let made = self.gestures.touch(time_ns, points);
        self.gestured(made);
    }

    /// Where the fingers were last before they change, when no frame showed it: what a drag moves stays where it is seen
    /// and goes on from there at the finger's speed.
    pub fn touch_unshown(&mut self, time_ns: u64, points: &[input::Point]) {
        let made = self.gestures.unshown(time_ns, points);
        self.gestured(made);
    }

    fn gestured(&mut self, made: Vec<Gesture>) {
        for g in made {
            match g {
                Gesture::Down { x, y } => {
                    let items = &self.items;
                    let hit: Vec<&Item<A::Msg>> = self.hit(x, y).into_iter().filter_map(|i| items.get(i)).collect();
                    // The innermost view that takes the tap; a disabled one takes it and does nothing with it.
                    let tapped =
                        hit.iter().rev().find(|it| it.inert || it.on_tap.is_some() || it.on_text.is_some()).copied();
                    let tapped = tapped.filter(|it| !it.inert);
                    // (A text says which of its characters it was.)
                    let on_text = |it: &Item<A::Msg>, p| it.on_text.as_ref().map(|f| f(self.char_in(it, x, y), p));
                    let tap = tapped.and_then(|it| on_text(it, view::Press::Tap).or_else(|| it.on_tap.clone()));
                    let held = hit.iter().rev().find(|it| it.inert || it.on_hold.is_some());
                    let held = held.filter(|it| !it.inert).and_then(|it| it.on_hold.clone());
                    let long = hit.iter().rev().find(|it| it.inert || it.on_long.is_some() || it.on_text.is_some());
                    let long = long.filter(|it| !it.inert);
                    let long = long.and_then(|it| on_text(it, view::Press::Long).or_else(|| it.on_long.clone()));
                    self.hold = held.map(|m| (m, self.now + view::HOLD_FIRST, false));
                    self.tap = tap;
                    self.long = long.map(|m| (m, self.now + view::HOLD_FIRST));
                    // The innermost thing a finger moves: a draggable view, or a scrolling one.
                    let mut moves = hit.iter().rev().filter_map(|it| match (&it.on_drag, it.scroll) {
                        _ if it.on_grip.is_some() && !it.inert => {
                            let (text, [gx, gy]) = self.gripped(it, x, y)?;
                            Some((false, Target::Grip(it.on_grip.clone()?, text, [x + gx, y + gy])))
                        }
                        (Some(f), _) => Some((it.across, Target::App(f.clone(), it.path))),
                        (None, Some(_)) => Some((false, Target::Scroll(it.path, None))),
                        _ => None,
                    });
                    let first = moves.next();
                    // One that takes only sideways drags leaves the others to the next thing around it.
                    self.else_drag = match &first {
                        Some((true, _)) => moves.find(|m| !m.0).map(|m| m.1),
                        _ => None,
                    };
                    self.drag = first.map(|m| m.1);
                    // A gliding list stops under the finger; that touch is not a tap on what glides by.
                    let list = hit.iter().rev().find(|it| it.scroll.is_some()).map(|it| it.path);
                    self.held = None;
                    let wait = if list.is_some() { PRESS_WAIT } else { 0.0 };
                    let screen = self.size[0] * self.size[1];
                    // Big views are not controls; nor is an app's own surface (D65), which draws its own feedback.
                    let control = |it: &&Item<A::Msg>| {
                        it.size[0] * it.size[1] * it.scale * it.scale <= screen * PRESS_AREA
                            && it.pixels.is_none()
                            && it.on_text.is_none()
                    };
                    self.press = tapped.filter(control).map(|it| (it.path, self.now + wait, false));
                    if let Some(s) = list.and_then(|p| self.scrolls.get_mut(&p)) {
                        if s.s.passes(self.now) {
                            self.tap = None;
                            self.press = None;
                        }
                        s.s.hold(self.now);
                        self.held = list;
                        self.scrolled = true;
                    }
                }
                Gesture::Tap { .. } => {
                    self.long = None;
                    // A control (what shows a press) ticks when its tap is taken; a page that takes taps does not.
                    let control = self.press.is_some();
                    self.release();
                    self.let_go();
                    let held = self.hold.take().is_some_and(|(_, _, sent)| sent);
                    if let Some(m) = self.tap.take().filter(|_| !held) {
                        if control {
                            self.felt(style::Motion::SpatialFast);
                        }
                        self.send(m);
                    }
                }
                Gesture::Drag { phase, dx, dy, vx, vy } => {
                    self.following = phase != Phase::End;
                    // A finger that moves is not pressing what it went down on.
                    if phase == Phase::Start {
                        (self.hold, self.long) = (None, None);
                        self.release();
                        if let Some(other) = self.else_drag.take().filter(|_| dy.abs() > dx.abs()) {
                            self.drag = Some(other);
                        }
                        // (A solid view, a sheet, is over what it belongs over already: it stays in its place in the
                        // order, under what the system shows above it.)
                        if let Some(Target::App(_, path)) = &self.drag
                            && !self.items.iter().any(|it| it.path == *path && it.solid)
                        {
                            self.lifted = Some(*path);
                        }
                    }
                    self.pulled_to = (phase != Phase::End).then_some((dx, dy));
                    self.dragged(phase, dx, dy, vx, vy);
                }
                Gesture::Cancel => {
                    (self.following, self.pulled_to) = (false, None);
                    self.dragging = None;
                    (self.hold, self.long) = (None, None);
                    self.release();
                    (self.tap, self.drag, self.else_drag) = (None, None, None);
                    self.let_go();
                }
            }
        }
    }

    /// The fingers are not heard any more (the screen went off): what they hold is let go where it is, and what they
    /// pressed is not taken as tapped.
    pub fn cancel_touch(&mut self) {
        self.gestures = Recogniser::new(self.gestures.slop());
        (self.tap, self.hold, self.long, self.else_drag) = (None, None, None, None);
        if let Some((dx, dy)) = self.pulled_to {
            self.dragged(Phase::End, dx, dy, 0.0, 0.0);
        }
        (self.drag, self.dragging, self.following, self.pulled_to) = (None, None, false, None);
        self.release();
        self.let_go();
    }

    /// The leading finger drags (totals since down, velocity; pixels): what it went down on moves.
    fn dragged(&mut self, phase: Phase, dx: f32, dy: f32, vx: f32, vy: f32) {
        match self.drag.clone() {
            Some(Target::App(f, path)) => {
                self.dragging = (phase != Phase::End).then_some(path);
                let u = self.unit;
                let m = f(Drag { phase, dx: dx / u, dy: dy / u, vx: vx / u, vy: vy / u });
                if phase == Phase::End {
                    self.fling = Some((path, vx, vy));
                    self.drag = None;
                    self.let_go();
                }
                self.send(m);
            }
            Some(Target::Scroll(p, base)) => {
                let Some(s) = self.scrolls.get_mut(&p) else { return };
                let (d, v) = (along([dx, dy], s.axis), along([vx, vy], s.axis));
                let base = base.unwrap_or(d);
                // The content moves with the finger: a finger going up scrolls further down.
                s.s.drag(base - d);
                self.drag = Some(Target::Scroll(p, Some(base)));
                if phase == Phase::End {
                    s.s.release(-v, self.now);
                    (self.drag, self.held) = (None, None);
                }
                self.scrolled = true;
            }
            Some(Target::Grip(f, text, [x, y])) => {
                let Some(it) = self.items.iter().find(|it| it.path == text) else { return };
                let m = f(self.char_in(it, x + dx, y + dy));
                if phase == Phase::End {
                    self.drag = None;
                    self.let_go();
                }
                self.send(m);
            }
            None => {}
        }
    }

    /// How far along a view that follows a page is, and its opacity there.
    fn folded(&self, f: &Folded, t: f64) -> (f32, f32) {
        f.fold.at(self.scrolls.get(&f.page).map_or(0.0, |s| s.s.at(t).0 / self.unit.max(f32::EPSILON)))
    }

    /// Items under (x, y) as shown now, back to front: a filled view where its card is on screen, any other view
    /// where its frame will be.
    /// A view in a scrolling one counts only where its viewport shows it.
    fn hit(&self, x: f32, y: f32) -> Vec<usize> {
        let t = self.now;
        let fx = self.scroll_fx(t);
        let mut hit: Vec<usize> = (self.items.iter().enumerate())
            // (What is not to be seen is not there for a finger.)
            .filter(|(_, it)| it.opacity > 0.0 && it.fold.is_none_or(|f| self.folded(&f, t).1 > 0.0))
            .filter(|(_, it)| {
                let (cx, cy, w, h) = match self.live.get(&(it.path, Role::Fill)) {
                    Some(l) => {
                        let [cx, cy, w, h, _, s] = l.v.map(|v| v.at(t).0);
                        (cx, cy, w * s, h * s)
                    }
                    None => (it.centre[0], it.centre[1], it.size[0] * it.scale, it.size[1] * it.scale),
                };
                let (o, clip) = match it.under.and_then(|p| fx.get(&p)) {
                    Some(&(o, c)) => (o, Some(c)),
                    None => ([0.0; 2], None),
                };
                let (cx, cy) = (cx + o[0], cy + o[1]);
                let inside = clip.is_none_or(|c| x >= c.x && x <= c.x + c.w && y >= c.y && y <= c.y + c.h);
                inside && (x - cx).abs() <= w * 0.5 && (y - cy).abs() <= h * 0.5
            })
            .map(|(i, _)| i)
            .collect();
        // Behind a solid view only what it is in is under the finger.
        let front = hit.iter().rev().copied().find(|&i| self.items.get(i).is_some_and(|it| it.solid));
        if let Some(it) = front.and_then(|i| self.items.get(i)) {
            hit.retain(|&i| {
                front.is_some_and(|f| i >= f) || self.items.get(i).is_some_and(|b| it.line.contains(&b.path))
            });
        }
        hit
    }

    /// Brings the scene to time `now_ns`: rebuilds and diffs the view if the state changed, then moves every layer
    /// along its springs. True when the scene changed (draw it); false when it is as last time (draw nothing).
    /// Turns the scene's one light (D121) toward `light`: glass rims follow it in the renderer, shadows move away
    /// from it here. It glides there on a short spring, a step every frame: a sensor measures more slowly than
    /// the screen draws, and a light jumping from reading to reading shows. Nothing is laid out again.
    pub fn set_light(&mut self, light: [f32; 2]) {
        if self.light.iter().zip(light).all(|(v, x)| v.target() == x) {
            return;
        }
        let t = self.now;
        for (v, x) in self.light.iter_mut().zip(light) {
            v.retarget(x, LIGHT_SPRING, t);
        }
        // (The next frame moves it and draws.)
        self.moved = true;
    }

    /// The light where its spring is at `t`: the scene lit from there, the shadows shifted by its turn.
    fn step_light(&mut self, t: f64) -> bool {
        let [x, y] = self.light.each_ref().map(|v| v.at(t).0);
        // (As long as it is, up to 1: a light from nearly straight above is short. Made whole again it would swing
        // right round where it passes the middle.)
        let len = (x * x + y * y).sqrt();
        let now = if len > 1.0 { [x / len, y / len] } else { [x, y] };
        let was = self.scene.light;
        if was == now {
            return false;
        }
        self.scene.light = now;
        for (_, l) in self.live.iter_mut().filter(|(k, _)| k.1 == Role::Shadow) {
            let Some(&Paint::Shadow { blur, .. }) = self.scene.get(l.id).map(|x| x.paint()) else { continue };
            let (a, b) = (drop(was, blur), drop(now, blur));
            for (v, d) in l.v.iter_mut().zip([b[0] - a[0], b[1] - a[1]]) {
                v.shift(d);
            }
        }
        true
    }

    pub fn frame(&mut self, now_ns: u64) -> bool {
        let t = now_ns as f64 / 1e9;
        self.now = self.now.max(t);
        // A lazy list scrolled past the rows it has builds the next ones (half a screen ahead each way).
        for s in self.scrolls.values() {
            if let Some((count, ext, first, end)) = s.lazy {
                let (pos, view) = (s.s.at(t).0, s.s.view);
                let a = ((pos / ext).floor().max(0.0) as usize).min(count);
                let b = (((pos + view) / ext).ceil().max(0.0) as usize).min(count);
                self.dirty |= a < first || b > end;
            }
        }
        // A press waiting out its time shows now (the view rebuilds with it), or keeps the frames coming until then.
        let mut waiting = false;
        if let Some((_, at, shown)) = &mut self.press
            && !*shown
        {
            if self.now >= *at {
                *shown = true;
                self.dirty = true;
            } else {
                waiting = true;
            }
        }
        // A finger resting on a view that repeats (a key): its message now, and the frames keep coming till then.
        if let Some((m, next, sent)) = &mut self.hold {
            if self.now >= *next {
                let m = m.clone();
                // From the planned time (no drift with the frame rate); after a stall, not a burst.
                let first = !*sent;
                (*next, *sent) = ((*next + view::HOLD_REPEAT).max(self.now), true);
                // The hold takes: felt once, not at every repeat.
                if first {
                    self.felt(style::Motion::Spatial);
                }
                self.send(m);
            }
            waiting = true;
        }
        // A finger that has rested long enough on a view that takes that: once, and the finger is done.
        if let Some((_, at)) = &self.long {
            if self.now >= *at {
                if let Some((m, _)) = self.long.take() {
                    (self.tap, self.drag, self.else_drag, self.hold) = (None, None, None, None);
                    self.release();
                    self.let_go();
                    self.felt(style::Motion::Spatial);
                    self.send(m);
                }
            } else {
                waiting = true;
            }
        }
        // One that changes with every frame would never be ready: once passed over, it is shown before the rebuild
        // gives it its next colour.
        if self.fresh.values().any(|f| f.passed) {
            self.swap_fresh(t);
        }
        let rebuilt = self.dirty;
        if self.dirty {
            self.dirty = false;
            self.rebuild(t);
        }
        let lit = self.step_light(t);
        // A dragged view let go is drawn in its place again once it has come to rest.
        if let Some(p) = self.lifted
            && !matches!(self.drag, Some(Target::App(..)))
        {
            let lines = self.items.iter().filter(|it| it.line.contains(&p));
            let mut layers = lines.flat_map(|it| [Role::Shadow, Role::Fill, Role::Label].map(|r| (it.path, r)));
            if layers.all(|k| self.live.get(&k).is_none_or(|l| l.v.iter().all(|v| v.settled(t)))) {
                // (Put back in the order by a rebuild on the next frame.)
                self.lifted = None;
                self.dirty = true;
            }
        }
        let mut moving = waiting || lit || self.light.iter().any(|v| !v.settled(t));
        // A weight on its way: the text is set anew each frame until it is there.
        if self.weights.values().any(|v| !v.settled(t)) {
            (moving, self.dirty) = (true, true);
        }
        for l in self.live.values_mut().chain(self.dying.iter_mut().map(|(_, l)| l)) {
            let mut moves = false;
            for v in &mut l.v {
                moves |= v.rest(t);
            }
            l.flows &= moves;
            moving |= moves;
        }
        moving |= self.scrolls.values().any(|s| s.s.moving(t));
        moving |= self.groups.iter().any(|g| g.stage < 2 || !g.faded(t));
        let (scene, before) = (&mut self.scene, self.dying.len());
        self.dying.retain(|(_, l)| {
            let gone = l.v[4].settled(t) && l.v[4].target() <= 0.0;
            if gone {
                scene.remove(l.id);
            }
            !gone
        });
        if self.dying.len() != before {
            let ids: FastSet<LayerId> = self.scene.layers().map(|(id, _)| id).collect();
            self.order.retain(|id| ids.contains(id));
        }
        self.swap_fresh(t);
        let fx = self.scroll_fx(t);
        // Groups carried as one picture (D122): how far along each is, and how far its members move with it.
        let mut carried: HashMap<LayerId, [f32; 2]> = HashMap::default();
        // And the boxes that open: where each is, how solid.
        let mut opening: HashMap<LayerId, (Rect, f32)> = HashMap::default();
        for g in &mut self.groups {
            let p = if g.faded(t) { g.to } else { g.fade.at(t).0 }.clamp(0.0, 1.0);
            // Shown from this frame on (`place_groups` starts it): it is at its first place in this one already.
            let shown = g.stage == 2 || (g.stage == 1 && !g.waiting);
            let Some(m) = &mut g.morph else { continue };
            (m.shift, m.r) = ([0.0; 2], 1.0);
            if let Some(b) = m.open(p).filter(|_| p < 1.0) {
                opening.insert(g.id, (b, opened(p)));
            }
            if let Some(b) = m.rest.filter(|_| shown) {
                // Scaled about its own centre by the renderer, so moved by what the fixed point asks on top.
                let c = [b.x + b.w * 0.5, b.y + b.h * 0.5];
                // The frame's `from` is on the line to `to`; every other point as far from it as its size says.
                let Way { from, to, k, .. } = m.way;
                m.r = k + (1.0 - k) * p;
                let go = |i: usize, c: f32| match (from.get(i), to.get(i)) {
                    (Some(a), Some(b)) => a + (b - a) * (1.0 - p) + (c - a) * m.r - c,
                    _ => 0.0,
                };
                m.shift = [go(0, c[0]), go(1, c[1])];
                carried.insert(g.id, m.shift);
            }
        }
        let light = self.scene.light;
        let all = self.live.iter().map(|(&(_, r), l)| (r, l)).chain(self.dying.iter().map(|(r, l)| (*r, l)));
        for (role, l) in all {
            let [cx, cy, w, h, o, s] = l.v.map(|v| v.at(t).0);
            let Some(layer) = self.scene.place(l.id) else { continue };
            let (w, h) = if role == Role::Label { (layer.size[0], layer.size[1]) } else { (w.max(0.0), h.max(0.0)) };
            // (Words that wait for the new ones: their place is worked out for those.)
            let wait = l.wide.map_or(0.0, |new| (new - w) * (share(layer.paint()) - 0.5));
            let mut o = o;
            if let Some((k, full)) = l.grow.filter(|g| g.1 > 0.0) {
                o *= solid(s / full, k);
            }
            let (mut off, mut clip) = match l.under.and_then(|p| fx.get(&p)).or(l.kept.as_ref()) {
                Some(&(o, c)) => (o, Some(c)),
                None => ([0.0; 2], None),
            };
            if let Some(c) = clip.as_mut().filter(|_| l.flows) {
                let [x, y, gw, gh, ..] = l.v.map(|v| v.target());
                *c = on_way(&l.seen_in, c, &Rect::new(x - gw * 0.5 + off[0], y - gh * 0.5 + off[1], gw, gh));
            }
            if let Some((from, to, k, scale)) = l.shrink.filter(|m| m.3 > 0.0 && m.2 < 1.0) {
                // As far on its way as its own scale says: every point p of the frame it left is at
                // c + (p - from) * r, the frame's centre c on the line to where it goes.
                let r = (s / scale).clamp(k, 1.0);
                // Its own opacity only says when it is gone (its spring ends with the others'); what is seen
                // follows how far it has shrunk.
                o = l.shrink_from * solid(r, k);
                let f = (1.0 - r) / (1.0 - k);
                let c = [from[0] + (to[0] - from[0]) * f, from[1] + (to[1] - from[1]) * f];
                off = [off[0] * r, off[1] * r];
                clip =
                    clip.map(|q| Rect::new(c[0] + (q.x - from[0]) * r, c[1] + (q.y - from[1]) * r, q.w * r, q.h * r));
            }
            if let Some(d) = l.group.and_then(|g| carried.get(&g)) {
                off = [off[0] + d[0], off[1] + d[1]];
                clip = clip.map(|q| Rect::new(q.x + d[0], q.y + d[1], q.w, q.h));
            }
            layer.at = [cx + wait - w * 0.5 + off[0], cy - h * 0.5 + off[1]];
            layer.clip = clip;
            layer.scale = s;
            layer.glides = l.flows;
            if let Some(f) = l.fold {
                let pos = self.scrolls.get(&f.page).map_or(0.0, |s| s.s.at(t).0 / self.unit.max(f32::EPSILON));
                let (p, seen) = f.fold.at(pos);
                let k = 1.0 + (f.fold.scale - 1.0) * p;
                for (i, c) in [cx, cy].into_iter().enumerate() {
                    if let (Some(at), Some(o), Some(d)) = (layer.at.get_mut(i), f.at.get(i), f.fold.to.get(i)) {
                        *at += (o - c) * (1.0 - k) + d * self.unit * p;
                    }
                }
                layer.scale = s * k;
                o *= seen;
            }
            if let Some((b, solid)) = l.boxed.and_then(|g| opening.get(&g)) {
                // (A shadow keeps its own distance from the card.)
                let d = if role == Role::Shadow { drop(light, shadow_blur(layer.paint())) } else { [0.0; 2] };
                (layer.at, layer.scale) = ([b.x + d[0], b.y + d[1]], 1.0);
                layer.opacity = (o * solid).clamp(0.0, 1.0);
                self.scene.resize(l.id, [b.w, b.h]);
                continue;
            }
            layer.opacity = o.clamp(0.0, 1.0);
            if role != Role::Label {
                self.scene.resize(l.id, [w, h]);
            }
        }
        self.place_ghosts(t);
        // A colour change in the making keeps the frames coming: the renderer paints it over them.
        moving |= !self.fresh.is_empty();
        self.place_fresh();
        moving |= self.ghosts.values().any(|g| !g.fade.settled(t));
        self.place_groups(t);
        if self.box_waits() {
            self.box_since = self.box_since.or(Some(t));
        } else {
            self.box_waited = self.box_since.take().map(|s| (t - s) as f32 * 1000.0).or(self.box_waited);
            for l in self.live.values_mut() {
                if let Some((to, spring)) = l.held.take() {
                    l.v[4].retarget(to, spring, t);
                }
            }
        }
        let scrolled = std::mem::take(&mut self.scrolled);
        // (Layers that wait to be painted ahead need frames to be painted in: without them they waited for the next
        // touch, and the sky with them.)
        let changed = moving || rebuilt || self.moved || scrolled || self.waits;
        self.moved = moving;
        changed
    }

    /// Puts each colour change's old paint right over its layer, at the share of the old colour still showing; ends
    /// those that have faded out.
    fn place_ghosts(&mut self, t: f64) {
        let mut ended = vec![];
        for (k, g) in &self.ghosts {
            let owner = self.live.get(k).and_then(|l| self.scene.get(l.id));
            let Some(o) = owner.map(|o| (o.at, o.size, o.scale, o.opacity, o.clip, o.glides)) else { continue };
            let f = g.fade.at(t).0.clamp(0.0, 1.0);
            if g.fade.settled(t) {
                ended.push(*k);
            }
            let Some(layer) = self.scene.place(g.id) else { continue };
            (layer.at, layer.scale, layer.opacity, layer.clip) = (o.0, o.2, o.3 * f, o.4);
            layer.glides = o.5;
            if k.1 == Role::Label {
                // Other words are as wide as they are: they start, or have their middle, where the new ones do.
                let (held, own) = (share(layer.paint()), layer.size);
                layer.at = beside(layer.at, o.1, own, held);
                if g.words {
                    // One turns into the other: both are as tall as what lies between them, and what one loses the
                    // other gains, so there is no moment without words and none where their size jumps.
                    let tall = o.1[1] + (own[1] - o.1[1]) * f;
                    let turn = |layer: &mut render::Layer| {
                        let by = tall / layer.size[1].max(1.0);
                        layer.at[0] += (held - 0.5) * layer.size[0] * o.2 * (1.0 - by);
                        layer.scale = o.2 * by;
                    };
                    let gone = 1.0 - f;
                    let come = gone * gone * (3.0 - 2.0 * gone);
                    layer.opacity = o.3 * (1.0 - come);
                    turn(layer);
                    if let Some(l) = self.live.get(k).and_then(|l| self.scene.place(l.id)) {
                        l.opacity = o.3 * come;
                        turn(l);
                    }
                }
                continue;
            }
            self.scene.resize(g.id, o.1);
        }
        for k in &ended {
            let Some(g) = self.ghosts.remove(k) else { continue };
            self.scene.remove(g.id);
            self.order.retain(|id| *id != g.id);
        }
    }

    /// How long the last box that opened or closed waited for its picture, ms (told once).
    pub fn box_waited(&mut self) -> Option<f32> {
        self.box_waited.take()
    }

    /// Whether something the user asked for (a box that opens or closes, a menu at a row) waits for its picture: the
    /// screen stands still meanwhile.
    pub fn box_waits(&self) -> bool {
        self.groups.iter().any(|g| g.stage < 2 && g.asked)
    }

    /// Starts, places and ends the fading groups (D35). A group holds its members' layers on screen (their shown
    /// part, in whole pixels); one that has faded in splits into its members at the first change inside it, one that
    /// has faded out goes with them.
    fn place_groups(&mut self, t: f64) {
        if self.groups.is_empty() {
            return;
        }
        let mut boxes: HashMap<LayerId, Rect> = HashMap::default();
        let mode = self.scene.mode;
        for (_, l) in self.scene.layers() {
            if let Some(g) = l.group.filter(|_| l.opacity > 0.0 && l.paint().shown(mode)) {
                let r = l.drawn(mode);
                if !r.is_empty() {
                    boxes.entry(g).and_modify(|b| *b = b.union(&r)).or_insert(r);
                }
            }
        }
        let mut ended = vec![];
        for g in &mut self.groups {
            match g.stage {
                0 => g.stage = 1,
                1 if g.waiting => {}
                1 => {
                    g.stage = 2;
                    g.fade.retarget(g.to, g.spring, t);
                }
                _ if g.faded(t) && g.leaving => {
                    ended.push((g.id, true));
                    continue;
                }
                _ => {}
            }
            let Some(layer) = self.scene.place(g.id) else { continue };
            // Members off screen are not drawn into it.
            let screen = Rect::new(0.0, 0.0, self.size[0], self.size[1]);
            let b = boxes.get(&g.id).map_or(Rect::default(), |b| b.intersect(&screen));
            let (mut x0, mut y0) = (b.x.floor(), b.y.floor());
            let (x1, y1) = ((b.x + b.w).ceil(), (b.y + b.h).ceil());
            let mut size = [(x1 - x0).max(1.0), (y1 - y0).max(1.0)];
            layer.opacity = if g.faded(t) { g.to } else { g.fade.at(t).0 }.clamp(0.0, 1.0);
            (layer.scale, layer.clip) = (1.0, None);
            if let Some(m) = &mut g.morph {
                let p = layer.opacity;
                match m.rest.filter(|_| g.stage == 2) {
                    // On its way: its box as it was painted, moved with its members, at its size on the way.
                    Some(r) => {
                        // (Its size to the bit: a picture of another size is another picture.)
                        (x0, y0, size) = (r.x + m.shift[0], r.y + m.shift[1], [r.w, r.h]);
                        layer.scale = m.r;
                        layer.opacity = if m.way.boxes.is_some() { opened(p) } else { solid(m.r, m.way.k) };
                        // Cut off where the box ends; what hangs out of it at its place (a list that runs on to
                        // the screen's edge) comes out as it opens.
                        layer.clip = m.open(p).filter(|_| p < 1.0).zip(m.way.boxes).map(|(b, [_, own])| {
                            let over = |a: f32, b: f32| (a - b).max(0.0) * p;
                            let (l, t) = (over(own.x, r.x), over(own.y, r.y));
                            let (e, f) = (over(r.x + r.w, own.x + own.w), over(r.y + r.h, own.y + own.h));
                            Rect::new(b.x - l, b.y - t, b.w + l + e, b.h + t + f)
                        });
                    }
                    // Not shown yet (its picture is being painted where its members are).
                    None => m.rest = Some(Rect::new(x0, y0, size[0], size[1])),
                }
            }
            layer.at = [x0, y0];
            // Arriving, the members show only through the group (at 0 until it fades); leaving, on their own until
            // the group's cache is painted.
            layer.live = !g.leaving || g.stage == 2;
            self.scene.resize(g.id, size);
            if g.stage == 2 && !g.leaving && g.faded(t) {
                // Glass cannot stay inside one: in a group's picture it is a card of its tint, not glass (D121).
                let glass = self.scene.members(g.id).any(|(_, m)| matches!(m.paint(), Paint::Glass { .. }));
                if glass {
                    ended.push((g.id, false));
                    continue;
                }
                let lit = self.scene.members(g.id).any(|(_, m)| matches!(m.paint(), Paint::Card { lit: true, .. }));
                let light = if lit { self.scene.light } else { [0.0; 2] };
                let held = self.scene.get(g.id).map(|l| (self.scene.version_of(g.id, l), light));
                match g.rest {
                    None => g.rest = held,
                    Some(r) if held != Some(r) => ended.push((g.id, false)),
                    _ => {}
                }
            }
        }
        if ended.is_empty() {
            return;
        }
        for &(gid, leaving) in &ended {
            self.scene.remove(gid);
            if leaving {
                let scene = &mut self.scene;
                self.dying.retain(|(_, l)| {
                    let mine = l.group == Some(gid) || l.boxed == Some(gid);
                    if mine {
                        scene.remove(l.id);
                    }
                    !mine
                });
            } else {
                for l in self.live.values_mut().filter(|l| l.boxed == Some(gid)) {
                    l.boxed = None;
                }
                for l in self.live.values_mut().filter(|l| l.group == Some(gid)) {
                    l.group = None;
                    if let Some(layer) = self.scene.place(l.id) {
                        layer.group = None;
                    }
                }
                let more = self.ghosts.values().map(|g| g.id).chain(self.fresh.values().map(|f| f.id));
                for id in more.collect::<Vec<_>>() {
                    if let Some(layer) = self.scene.place(id).filter(|l| l.group == Some(gid)) {
                        layer.group = None;
                    }
                }
            }
        }
        self.groups.retain(|g| !ended.iter().any(|e| e.0 == g.id));
        let ids: FastSet<LayerId> = self.scene.layers().map(|(id, _)| id).collect();
        self.order.retain(|id| ids.contains(id));
    }

    fn rebuild(&mut self, t: f64) {
        let mut view = self.app.view();
        let mut built = HashMap::default();
        let before = self.scroll_fx(t);
        let near = |p: u64| self.scrolls.get(&p).map(|s| (s.s.at(t).0, s.s.view));
        expand(&mut view, 0, 0, &near, self.size, self.unit, &mut built);
        // Living type (D127): each text at the weight it has reached; layout measures it there.
        let pressed = self.press.and_then(|(p, _, shown)| shown.then_some(p));
        let mut seen = FastSet::default();
        weigh(&mut view, 0, 0, false, &mut Weigh { t, pressed, weights: &mut self.weights, seen: &mut seen });
        self.weights.retain(|p, _| seen.contains(p));
        let frames =
            layout::layout_with(&view, Rect::new(0.0, 0.0, self.size[0], self.size[1]), self.unit, &mut self.texts);
        let default = if self.scene.mode == Mode::Minimal { Spring::QUICK } else { Spring::SMOOTH };
        let mut items = vec![];
        let pressed = self.press.and_then(|(p, _, shown)| shown.then_some(p));
        let mut cx = Flat {
            frames: &frames,
            i: 0,
            unit: self.unit,
            out: &mut items,
            pressed,
            dragged: self.dragging,
            screen: self.size,
        };
        let root = Ctx {
            parent: 0,
            x: Xform { s: 1.0, t: [0.0; 2] },
            opacity: 1.0,
            spring: default,
            under: None,
            list: None,
            inert: false,
            apart: false,
            spill: None,
            fold: None,
        };
        flatten(&view, 0, root, &[], &Rc::from([]), &mut cx);
        bring_near(&mut items, &before);
        find_pages(&mut items);
        // Scrolling views: kept by path (new ones start at their start), their frames moved like layers.
        let old: FastSet<u64> = self.scrolls.keys().copied().collect();
        let mut order = vec![];
        for it in &items {
            let Some((axis, max, len)) = it.scroll else { continue };
            let target = [it.centre[0], it.centre[1], it.size[0], it.size[1], it.spill, it.scale];
            let s = self.scrolls.entry(it.path).or_insert_with(|| Scrolling {
                s: Scroller::default(),
                axis,
                frame: target.map(Value::new),
                outer: None,
                lazy: None,
            });
            for (v, &x) in s.frame.iter_mut().zip(&target) {
                if v.target() != x {
                    v.retarget(x, it.spring, t);
                }
            }
            (s.axis, s.outer) = (axis, it.under);
            s.s.bounds(max, len, t);
            s.lazy = built.get(&it.path).copied();
            order.push(it.path);
        }
        self.scrolls.retain(|p, _| order.contains(p));
        self.scroll_order = order;
        self.keep_in_sight(&items, t);
        let fling = self.fling.take();
        // Rows a list builds or drops as it scrolls just come and go (the list was there already).
        let instant = |list: Option<u64>| list.is_some_and(|p| old.contains(&p));
        let mut seen = FastSet::default();
        let mut order = vec![];
        let first = !self.built;
        self.built = true;
        let mode = self.scene.mode;
        // Subtrees arriving (D35): each new view under no other new one, with the layers of its subtree when they fade
        // in; more than one fade in as a group. New views under a group still fading in join it.
        let old_lines: HashMap<u64, Rc<[u64]>> = self.items.iter().map(|it| (it.path, it.line.clone())).collect();
        let fades =
            |it: &Item<A::Msg>| !first && it.spring.response > 0.0 && mode == Mode::Beautiful && !instant(it.list);
        let layers_of = |it: &Item<A::Msg>| {
            it.fill.map_or(0, |f| 1 + (f.elevation > 0.0) as usize)
                + it.label.is_some() as usize
                + it.pixels.is_some() as usize
        };
        let top_new = |it: &Item<A::Msg>| it.line.iter().copied().find(|p| !old_lines.contains_key(p));
        let mut arriving: HashMap<u64, LayerId> =
            self.groups.iter().filter(|g| !g.leaving && g.rest.is_none()).map(|g| (g.root, g.id)).collect();
        let mut sizes: HashMap<u64, usize> = HashMap::default();
        for it in items.iter().filter(|it| !old_lines.contains_key(&it.path) && fades(it)) {
            // A new view is on its own line, so it has a top new path (its own at least).
            *sizes.entry(top_new(it).unwrap_or(it.path)).or_default() += layers_of(it);
        }
        // Morphs (D122): where each marked view is on screen, the old ones and the ones of this build (centre and
        // size in pixels, with its scrolling view's offset).
        let marked = |list: &[Item<A::Msg>]| -> Vec<Marked> {
            let roots = list.iter().filter_map(|it| Some((it, *it.marks.last().filter(|m| m.root == it.path)?)));
            // (One nobody sees, or scrolled out of sight, is no place to come from or go to.)
            let seen = roots.filter(|(it, _)| it.opacity > 0.0).filter_map(|(it, mark)| {
                let (off, clip) = match it.under.and_then(|p| before.get(&p)) {
                    Some(&(o, c)) => (o, Some(c)),
                    None => ([0.0; 2], None),
                };
                let centre = [it.centre[0] + off[0], it.centre[1] + off[1]];
                let size = [it.size[0] * it.scale, it.size[1] * it.scale];
                let r = Rect::new(centre[0] - size[0] * 0.5, centre[1] - size[1] * 0.5, size[0], size[1]);
                let letters = it.label.as_ref().filter(|_| it.fill.is_none()).map(|(l, _)| l.size * it.scale);
                let m = Marked { mark, key: it.key, centre, size, letters };
                clip.is_none_or(|c| !mark.unfold || c.intersects(&r)).then_some(m)
            });
            seen.collect()
        };
        let (was, is) = (marked(&self.items), marked(&items));
        // A page: half the screen or more. One that comes, and the one it takes the place of, is what the user just asked
        // for: nothing else moves until it is there, so its picture is made at once ([`Group::asked`]). In the room other
        // frames leave there was none under glass, and it came half a second later.
        let half = self.size[0] * self.size[1] * 0.5;
        let pages = |list: &[Item<A::Msg>]| -> FastSet<u64> {
            list.iter().filter(|it| it.size[0] * it.size[1] >= half).map(|it| it.path).collect()
        };
        let (pages_was, pages_is) = (pages(&self.items), pages(&items));
        // What leaves goes with the spring it had, as it came.
        let old_springs: HashMap<u64, Spring> = self.items.iter().map(|it| (it.path, it.spring)).collect();
        let old_marks: HashMap<u64, Rc<[Mark]>> =
            self.items.iter().filter(|it| !it.marks.is_empty()).map(|it| (it.path, it.marks.clone())).collect();
        let comes = |root: u64| !old_lines.contains_key(&root);
        // A thing that holds glass is carried as one picture (its group): glass that moved by itself would be made
        // anew in every frame, its backdrop blurred again. One that opens like a box always is.
        let glassy = |list: &[Item<A::Msg>]| -> FastSet<u64> {
            let glass = list.iter().filter(|it| it.fill.is_some_and(|f| f.glass.is_some()));
            glass.flat_map(|it| it.marks.iter().map(|m| m.root)).collect()
        };
        let (glass_was, glass_is) = (glassy(&self.items), glassy(&items));
        // A box opens or closes from this build on, or waits for its picture since one before: fades wait with it.
        let stays: FastSet<u64> = items.iter().map(|it| it.path).collect();
        let turns = |m: &Mark, moves: &dyn Fn(u64) -> bool, own: &[Marked], other: &[Marked]| {
            m.unfold && Way::of(&[*m], moves, own, other).is_some()
        };
        let goes = |root: u64| !stays.contains(&root);
        let hold = mode == Mode::Beautiful
            && (self.box_waits()
                || items.iter().any(|it| it.near.is_some() && !old_lines.contains_key(&it.path))
                || is.iter().any(|m| turns(&m.mark, &comes, &is, &was))
                || was.iter().any(|m| turns(&m.mark, &goes, &was, &is)));
        // Views in a group that was on its way before go with that.
        let under_way: FastSet<u64> = arriving.keys().copied().collect();
        // A scrolling view new with the thing it is in: its frame (the clip of its rows) grows with it.
        for it in items.iter().filter(|it| it.scroll.is_some() && !old.contains(&it.path)) {
            let way = Way::of(&it.marks, &comes, &is, &was)
                .filter(|w| fades(it) && w.boxes.is_none() && !glass_is.contains(&w.mark.root));
            let (Some(Way { from, to, k, .. }), Some(s)) = (way, self.scrolls.get_mut(&it.path)) else { continue };
            let start = [to[0] + (it.centre[0] - from[0]) * k, to[1] + (it.centre[1] - from[1]) * k, it.scale * k];
            for (i, x) in [(0, start[0]), (1, start[1]), (5, start[2])] {
                if let Some(v) = s.frame.get_mut(i) {
                    let end = v.target();
                    *v = Value::new(x);
                    v.retarget(end, it.spring, t);
                }
            }
        }
        // What leaves becomes what comes, where they are alike (D156).
        let flows = if first || mode != Mode::Beautiful {
            vec![]
        } else {
            let after = self.scroll_fx(t);
            let carried = |it: &Item<A::Msg>, new: bool| match new {
                true => Way::of(&it.marks, &comes, &is, &was).is_some(),
                false => Way::of(&it.marks, &goes, &was, &is).is_some(),
            };
            let free = |it: &Item<A::Msg>, new: bool| {
                !carried(it, new) && !it.list.is_some_and(|l| old.contains(&l) && stays.contains(&l))
            };
            let olds = flow::sides(&self.items, &|p| !stays.contains(&p), &|it| free(it, false), &before, self.size);
            let news = flow::sides(&items, &|p| comes(p), &|it| free(it, true), &after, self.size);
            if olds.is_empty() || news.is_empty() {
                vec![]
            } else {
                flow::pairs(&olds, &news, &flow::lists(&self.items, &items), self.size[1])
            }
        };
        let mut flowed: FastSet<(u64, Role)> = FastSet::default();
        for f in &flows {
            for &role in f.roles {
                self.hand_over((f.from, role), (f.to, role), f.shift, t).then(|| flowed.insert((f.to, role)));
            }
        }
        if !flowed.is_empty() {
            // (What has flown is not new: it is in no group that fades in.)
            sizes.clear();
            for it in items.iter().filter(|it| !old_lines.contains_key(&it.path) && fades(it)) {
                let have = [Role::Shadow, Role::Fill, Role::Label].iter().filter(|r| flowed.contains(&(it.path, **r)));
                *sizes.entry(top_new(it).unwrap_or(it.path)).or_default() += layers_of(it).saturating_sub(have.count());
            }
        }
        let mut grouped = FastSet::default();
        let shade = self.app.shade().clamp(0.0, 1.0);
        // A lifted view's layers go over all others (under what is leaving).
        let mut top = vec![];
        let mut want: Vec<(Role, Paint, [f32; 2], [f32; 2])> = Vec::with_capacity(4);
        for it in &items {
            let flung = fling.filter(|f| it.line.contains(&f.0));
            let lifted = self.lifted.is_some_and(|p| it.line.contains(&p));
            let order = if lifted { &mut top } else { &mut order };
            // (One list for all views, emptied by each: no allocation a view.)
            if let Some(f) = it.fill {
                if f.elevation > 0.0 {
                    let blur = f.elevation * self.unit;
                    let shadow = Paint::Shadow { radius: f.radius * self.unit, blur };
                    // Cast away from the scene's one light (D121), the light the glass rims show.
                    want.push((Role::Shadow, shadow, drop(self.scene.light, blur), it.size));
                }
                let card = match f.glass {
                    Some([blur, bend]) => Paint::Glass {
                        radius: f.radius * self.unit,
                        tint: f.color,
                        blur: blur * self.unit,
                        bend: bend * self.unit,
                    },
                    None if f.wash => Paint::Wash { color: f.color },
                    None => {
                        // A thing with round corners has the rim glass has. Not a page from edge to edge, and not
                        // what is thinner than its own rim (a line, a progress bar).
                        let thing = f.radius > 0.0 && it.size[0].min(it.size[1]) >= THING * self.unit;
                        Paint::Card { color: f.color, radius: f.radius * self.unit, elevation: 0.0, lit: thing }
                    }
                };
                want.push((Role::Fill, card, [0.0; 2], it.size));
            }
            if let Some(p) = &it.pixels {
                want.push((Role::Pixels, Paint::Pixels(p.clone()), [0.0; 2], it.size));
            }
            if let Some((lb, r)) = &it.label {
                let paint = Paint::Text {
                    text: lb.text.clone(),
                    font: lb.font.clone(),
                    size: lb.size * self.unit,
                    color: lb.color,
                    align: lb.align,
                };
                // Half a pixel of slack on the right: the same text never wraps differently in its own measured box.
                // The label box's centre relative to the view's centre, unscaled.
                let off = [r.x + (r.w + 0.5) * 0.5, r.y + r.h * 0.5];
                want.push((Role::Label, paint, off, [r.w + 0.5, r.h]));
            }
            for (role, paint, off, size) in want.drain(..) {
                let key = (it.path, role);
                seen.insert(key);
                // The label's offset scales with the view; the shadow's drop does not.
                let k = if role == Role::Label { it.scale } else { 1.0 };
                let centre = [it.centre[0] + off[0] * k, it.centre[1] + off[1] * k];
                let opacity = if role == Role::Shadow { it.opacity * shade } else { it.opacity };
                let target = [centre[0], centre[1], size[0], size[1], opacity, it.scale];
                match self.live.get_mut(&key) {
                    Some(l) => {
                        // Moved by something else now (a finger pushing it): it is here, solid.
                        if l.v[5].target() != target[5] {
                            l.grow = None;
                        }
                        l.held = (hold && l.v[4].target() != target[4]).then_some((target[4], it.spring));
                        let held = l.held.is_some();
                        for (i, (v, &x)) in l.v.iter_mut().zip(&target).enumerate() {
                            if v.target() != x && !(i == 4 && held) {
                                v.retarget(x, it.spring, t);
                            }
                        }
                        if let Some((_, vx, vy)) = flung {
                            l.v[0].kick(vx, t);
                            l.v[1].kick(vy, t);
                        }
                        (l.under, l.list, l.fold) = (it.under, it.list, it.fold);
                        let old = self.scene.get(l.id).map(|x| x.paint().clone());
                        // On a page that flows into another, words that change do so over the same time, painted ahead.
                        // (Words that change again and again meanwhile, a running clock, are set as they are.)
                        let turns = old.as_ref().is_some_and(|o| *o != paint)
                            && !self.fresh.get(&key).is_some_and(|f| f.passed)
                            && (flowed.contains(&key)
                                || role == Role::Label
                                    && !it.apart
                                    && (!flowed.is_empty() || self.fresh.contains_key(&key)));
                        if role == Role::Label && !turns {
                            self.scene.resize(l.id, size);
                            l.wide = None;
                        } else if role == Role::Label {
                            // It starts (or has its middle) where the old words did.
                            let was = l.wide.or(self.scene.get(l.id).map(|x| x.size[0])).unwrap_or(size[0]);
                            l.v[0].shift((was - size[0]) * (share(&paint) - 0.5));
                            l.v[0].retarget(target[0], it.spring, t);
                            l.wide = Some(size[0]);
                        }
                        let recolour = turns
                            || old.as_ref().filter(|o| **o != paint).is_some_and(|o| {
                                color_of(o).is_some() && color_of(&paint).is_some_and(|now| with_color(o, now) == paint)
                            });
                        if recolour {
                            // Only its colour changed: the new paint is made ready in a hidden layer under it
                            // ([`Fresh`]); this layer shows the old one until then, and then fades out over it.
                            match self.fresh.get_mut(&key) {
                                Some(f) => {
                                    if self.scene.get(f.id).is_some_and(|x| *x.paint() != paint) {
                                        self.scene.set_paint(f.id, paint);
                                        (f.age, f.passed) = (0, true);
                                    }
                                    if role == Role::Label {
                                        self.scene.resize(f.id, size);
                                    }
                                    f.spring = it.spring;
                                    f.alone |= turns;
                                }
                                None => {
                                    let id = self.scene.add([0.0; 2], size, paint);
                                    if let Some(layer) = self.scene.place(id) {
                                        (layer.group, layer.opacity) = (l.group, 0.0);
                                    }
                                    let f = Fresh {
                                        id,
                                        spring: it.spring,
                                        age: 0,
                                        passed: false,
                                        waiting: false,
                                        alone: turns,
                                    };
                                    self.fresh.insert(key, f);
                                }
                            }
                        } else {
                            // The same paint as shown (a change taken back before it was ready), or more than
                            // the colour changed: nothing is in the making any more.
                            if let Some(f) = self.fresh.remove(&key) {
                                self.scene.remove(f.id);
                            }
                            self.scene.set_paint(l.id, paint);
                        }
                        if let Some(g) = l.group.filter(|g| grouped.insert(*g)) {
                            order.push(g);
                        }
                        if let Some(f) = self.fresh.get(&key) {
                            order.push(f.id);
                        }
                        order.push(l.id);
                        if let Some(g) = self.ghosts.get(&key) {
                            order.push(g.id);
                        }
                    }
                    None => {
                        let id = self.scene.add([centre[0] - size[0] * 0.5, centre[1] - size[1] * 0.5], size, paint);
                        let mut v = target.map(Value::new);
                        let mut held = None;
                        let new = !old_lines.contains_key(&it.path);
                        // The thing it opens from is there: it grows out of it (each layer from its place in
                        // the small frame), no group, since its layers move.
                        let grows = if new && fades(it) { Way::of(&it.marks, &comes, &is, &was) } else { None };
                        // (Not one that opens like a box inside a group on its way since before.)
                        let grows =
                            grows.filter(|w| w.boxes.is_none() || !it.line.iter().any(|p| under_way.contains(p)));
                        // With glass in it: as one picture, its group carried.
                        let carried =
                            grows.filter(|w| w.boxes.is_some() || glass_is.contains(&w.mark.root)).map(Carried::new);
                        let opens = carried.filter(|c| c.way.boxes.is_some()).map(|c| c.way.mark.root);
                        let grows = grows.filter(|_| carried.is_none());
                        if let Some(Way { from, to, k, .. }) = grows {
                            let start =
                                [to[0] + (target[0] - from[0]) * k, to[1] + (target[1] - from[1]) * k, target[5] * k];
                            for (i, x) in [(0, start[0]), (1, start[1]), (5, start[2])] {
                                if let (Some(v), Some(&end)) = (v.get_mut(i), target.get(i)) {
                                    *v = Value::new(x);
                                    v.retarget(end, it.spring, t);
                                }
                            }
                        }
                        let grow = grows.map(|w| (w.k, target[5]));
                        // A box that opens has a group of its own, however little it holds.
                        let root = opens.or_else(|| {
                            top_new(it)
                                .filter(|r| new && fades(it) && grows.is_none() && sizes.get(r).is_some_and(|&n| n > 1))
                        });
                        let joins = match opens {
                            Some(root) => arriving.get(&root).copied(),
                            None => it.line.iter().find_map(|p| arriving.get(p)).copied().filter(|_| grows.is_none()),
                        };
                        let group = joins.or_else(|| {
                            let root = root?;
                            let g = self.scene.add([0.0; 2], [1.0; 2], Paint::Group);
                            if let Some(layer) = self.scene.place(g) {
                                layer.opacity = 0.0;
                            }
                            let (to, spring) = (1.0, it.spring);
                            self.groups.push(Group {
                                id: g,
                                root,
                                fade: Value::new(0.0),
                                to,
                                spring,
                                stage: 0,
                                leaving: false,
                                rest: None,
                                waiting: false,
                                asked: carried.is_some_and(|c| c.way.boxes.is_some())
                                    || pages_is.contains(&root)
                                    || items.iter().any(|x| x.near.is_some() && x.line.contains(&root)),
                                morph: carried,
                            });
                            arriving.insert(root, g);
                            Some(g)
                        });
                        // The card of a box that opens is the box itself, not in the picture of what it holds.
                        let card = opens == Some(it.path) && matches!(role, Role::Shadow | Role::Fill);
                        let boxed = group.filter(|_| card);
                        let group = group.filter(|_| !card);
                        if let Some(g) = group {
                            // Shown through its group only, at its own opacity.
                            if let Some(layer) = self.scene.place(id) {
                                layer.group = Some(g);
                            }
                            if grouped.insert(g) {
                                order.push(g);
                            }
                        } else if fades(it) && new && grows.is_none() && !card {
                            // New views fade in (not on the first frame: the first screen is just there).
                            // With something that was asked for, they wait for its picture: a veil is not there
                            // before the menu it is behind.
                            v[4] = Value::new(0.0);
                            match hold {
                                true => held = Some((target[4], it.spring)),
                                false => v[4].retarget(target[4], it.spring, t),
                            }
                        }
                        self.live.insert(
                            key,
                            Live {
                                id,
                                fold: it.fold,
                                v,
                                under: it.under,
                                list: it.list,
                                group,
                                kept: None,
                                shrink: None,
                                shrink_from: 1.0,
                                grow,
                                boxed,
                                held,
                                wide: None,
                                flows: false,
                                seen_in: Rect::default(),
                            },
                        );
                        order.push(id);
                    }
                }
            }
        }
        order.extend(top);
        // Subtrees leaving fade out where they are, on top, then go: as a group (D35) when more than one layer goes
        // with the removed view under no other removed one.
        let now: FastSet<u64> = items.iter().map(|it| it.path).collect();
        let top_gone = |p: u64| old_lines.get(&p).and_then(|line| line.iter().copied().find(|q| !now.contains(q)));
        // In the order they were drawn in (they stay over each other as they were).
        let mut gone: Vec<_> = self.live.keys().filter(|k| !seen.contains(k)).copied().collect();
        let rank: HashMap<LayerId, usize> = self.order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        gone.sort_by_cached_key(|k| self.live.get(k).and_then(|l| rank.get(&l.id)).copied().unwrap_or(usize::MAX));
        let mut sizes: HashMap<u64, usize> = HashMap::default();
        for k in &gone {
            *sizes.entry(top_gone(k.0).unwrap_or(k.0)).or_default() += 1;
        }
        let mut leaving: HashMap<u64, LayerId> = HashMap::default();
        for k in gone {
            let Some(mut l) = self.live.remove(&k) else { continue };
            if let Some(g) = self.ghosts.remove(&k) {
                self.scene.remove(g.id);
            }
            if let Some(f) = self.fresh.remove(&k) {
                self.scene.remove(f.id);
            }
            // Where its scrolling view had it, if that view goes too.
            l.kept = l.under.filter(|p| !self.scrolls.contains_key(p)).and_then(|p| before.get(&p).copied());
            let list_stays = l.list.is_some_and(|p| self.scrolls.contains_key(&p));
            if mode != Mode::Beautiful || list_stays {
                self.scene.remove(l.id);
                continue;
            }
            // The thing it came from is still there: it shrinks back into it, from where it is now.
            let goes = |root: u64| !now.contains(&root);
            let shrinks = old_marks.get(&k.0).and_then(|m| Way::of(m, &goes, &was, &is));
            let carried = shrinks.filter(|w| w.boxes.is_some() || glass_was.contains(&w.mark.root)).map(Carried::new);
            let closes = carried.filter(|c| c.way.boxes.is_some()).map(|c| c.way.mark.root);
            let shrinks = shrinks.filter(|_| carried.is_none());
            if let Some(Way { from, to, k: s, .. }) = shrinks {
                l.group = None;
                if let Some(layer) = self.scene.place(l.id) {
                    layer.group = None;
                }
                let [x, y, _, _, _, scale] = l.v.each_ref().map(|v| v.target());
                (l.shrink, l.shrink_from, l.grow) = (Some((from, to, s, scale)), l.v[4].at(t).0, None);
                let end = [(0, to[0] + (x - from[0]) * s), (1, to[1] + (y - from[1]) * s), (4, 0.0), (5, scale * s)];
                for (i, x) in end {
                    if let Some(v) = l.v.get_mut(i) {
                        v.retarget(x, default, t);
                    }
                }
                self.dying.push((k.1, l));
                continue;
            }
            let root = closes.or_else(|| top_gone(k.0)).unwrap_or(k.0);
            if closes.is_none() && sizes.get(&root).is_none_or(|&n| n < 2) {
                // Alone: fades on its own (out of any group it was arriving with).
                l.group = None;
                if let Some(layer) = self.scene.place(l.id) {
                    layer.group = None;
                }
                l.v[4].retarget(0.0, old_springs.get(&k.0).copied().unwrap_or(default), t);
                self.dying.push((k.1, l));
                continue;
            }
            let own = old_springs.get(&root).or(old_springs.get(&k.0)).copied().unwrap_or(default);
            let g = *leaving.entry(root).or_insert_with(|| {
                // Still arriving as a group from the same view: that group turns round.
                if let Some(g) = self.groups.iter_mut().find(|g| !g.leaving && g.root == root) {
                    // (It is live already: it fades out from where it is, at once.)
                    // Whole at its place: it goes to where the other one is now, not where it came from.
                    if let Some(c) = carried.filter(|_| g.faded(t)) {
                        g.morph = Some(Carried { rest: g.morph.and_then(|m| m.rest), ..c });
                    }
                    (g.leaving, g.to, g.stage) = (true, 0.0, 2);
                    g.morph = g.morph.or(carried);
                    g.fade.retarget(0.0, own, t);
                    return g.id;
                }
                let id = self.scene.add([0.0; 2], [1.0; 2], Paint::Group);
                if let Some(layer) = self.scene.place(id) {
                    layer.live = false;
                }
                let fade = Value::new(1.0);
                self.groups.push(Group {
                    id,
                    root,
                    fade,
                    to: 0.0,
                    spring: own,
                    stage: 0,
                    leaving: true,
                    rest: None,
                    waiting: false,
                    asked: carried.is_some_and(|c| c.way.boxes.is_some()) || pages_was.contains(&root),
                    morph: carried,
                });
                id
            });
            // The group fades what left as it was when it left: its members stop where they are (one still moving,
            // let go from a press or mid-flight, would change the group's cache every frame and repaint it).
            for v in &mut l.v {
                v.set(v.at(t).0);
            }
            let card = closes == Some(k.0) && matches!(k.1, Role::Shadow | Role::Fill);
            (l.group, l.boxed) = if card { (None, Some(g)) } else { (Some(g), None) };
            if let Some(layer) = self.scene.place(l.id) {
                layer.group = l.group;
            }
            self.dying.push((k.1, l));
        }
        for (_, l) in &self.dying {
            if let Some(g) = l.group.filter(|g| grouped.insert(*g)) {
                order.push(g);
            }
            order.push(l.id);
        }
        if order != self.order {
            self.scene.order(&order);
            self.order = order;
        }
        self.items = items;
    }
}

/// A card at least this thick (units) has the lit rim: thinner ones (a line, a progress bar) would be all rim.
const THING: f32 = 20.0;

/// Puts each view that asked for it where the thing it named is on screen ([`View::near`]).
fn bring_near<M>(items: &mut [Item<M>], fx: &HashMap<u64, ([f32; 2], Rect)>) {
    let corner = |it: &Item<M>| [it.centre[0] - it.size[0] * 0.5, it.centre[1] - it.size[1] * 0.5];
    let mut moves = vec![];
    for it in items.iter() {
        let Some(id) = it.near else { continue };
        let thing = items.iter().find(|x| {
            x.marks.last().is_some_and(|m| m.id == id && m.root == x.path)
                && !x.line.contains(&it.path)
                && x.opacity > 0.0
        });
        let (Some(thing), Some(parent)) = (thing, it.line.iter().rev().nth(1)) else { continue };
        let Some(room) = items.iter().find(|x| x.path == *parent) else { continue };
        let off = thing.under.and_then(|p| fx.get(&p)).map_or([0.0; 2], |f| f.0);
        let (to, at, r0) = (corner(thing), corner(it), corner(room));
        let d = [0, 1].map(|i: usize| {
            let v = |a: [f32; 2]| if i == 0 { a[0] } else { a[1] };
            // (Bigger than its room: at the room's start.)
            let last = v(r0) + (v(room.size) - v(it.size)).max(0.0);
            (v(to) + v(off)).min(last).max(v(r0)) - v(at)
        });
        moves.push((it.path, d));
    }
    for (path, d) in moves {
        for it in items.iter_mut().filter(|it| it.line.contains(&path)) {
            it.centre = [it.centre[0] + d[0], it.centre[1] + d[1]];
        }
    }
}

/// Finds the page each folding view follows: the first scrolling view in the nearest view that holds one.
fn find_pages<M>(items: &mut [Item<M>]) {
    if items.iter().all(|it| it.fold.is_none()) {
        return;
    }
    let pages: Vec<Rc<[u64]>> = items.iter().filter(|it| it.scroll.is_some()).map(|it| it.line.clone()).collect();
    for it in items.iter_mut() {
        let Some(f) = &mut it.fold else { continue };
        let above = it.line.iter().rev().skip_while(|p| **p != f.root).skip(1);
        f.page = above
            .filter_map(|a| pages.iter().find(|p| p.contains(a) && !p.contains(&f.root)))
            .find_map(|p| p.last().copied())
            .unwrap_or(0);
    }
}

/// Position and scale from layout space to the screen: p -> p * s + t.
#[derive(Clone, Copy)]
struct Xform {
    s: f32,
    t: [f32; 2],
}

/// What a view inherits from its ancestors (the things it is part of go beside it: [`flatten`]'s `marks`).
#[derive(Clone, Copy)]
struct Ctx {
    parent: u64,
    x: Xform,
    opacity: f32,
    spring: Spring,
    under: Option<u64>,
    list: Option<u64>,
    inert: bool,
    apart: bool,
    /// Where the foot is that scrolling views show past, and how far (layout pixels).
    spill: Option<(f32, f32)>,
    fold: Option<Folded>,
}

/// The flattening's input (frames in pre-order) and output.
struct Flat<'a, M> {
    frames: &'a [Rect],
    i: usize,
    unit: f32,
    out: &'a mut Vec<Item<M>>,
    /// The view a finger presses (path).
    pressed: Option<u64>,
    /// The view a finger drags (path): it and what it holds take no spring.
    dragged: Option<u64>,
    screen: [f32; 2],
}

fn path_of<M>(v: &View<M>, sibling: usize, parent: u64) -> u64 {
    // Unkeyed views are known by their place among their siblings.
    mix(parent, v.key.unwrap_or(sibling as u64 | 1 << 63))
}

/// Builds the rows of every lazy list near what it shows (`near`: a list's scroll position and viewport length,
/// if it is known; else it is at its start and as long as the screen). The rows not built are room in the padding,
/// so the list is as long as all of them. `built` gets each list's rows [first, end) and row length in pixels.
fn expand<M>(
    v: &mut View<M>,
    sibling: usize,
    parent: u64,
    near: &dyn Fn(u64) -> Option<(f32, f32)>,
    screen: [f32; 2],
    unit: f32,
    built: &mut HashMap<u64, (usize, f32, usize, usize)>,
) {
    let path = path_of(v, sibling, parent);
    if let Some(lz) = &v.lazy {
        let a = (v.axis == Axis::Column) as usize;
        let ext = lz.extent * unit;
        let (pos, view) = near(path).unwrap_or((0.0, along(screen, a)));
        let over = view * 0.5;
        let first = (((pos - over) / ext).floor().max(0.0) as usize).min(lz.count);
        let end = (((pos + view + over) / ext).ceil().max(0.0) as usize).min(lz.count).max(first);
        let len = Size::Fixed(lz.extent - v.spacing);
        v.children = (first..end)
            .map(|i| {
                let mut r = (lz.row)(i);
                r.key = r.key.or(Some(i as u64));
                if a == 1 {
                    r.height = len
                } else {
                    r.width = len
                }
                r
            })
            .collect();
        let (lead, trail) = padding_mut(&mut v.padding, a);
        *lead += first as f32 * lz.extent;
        *trail += (lz.count - end) as f32 * lz.extent;
        built.insert(path, (lz.count, ext, first, end));
    }
    for (n, k) in v.children.iter_mut().enumerate() {
        expand(k, n, path, near, screen, unit, built);
    }
}

/// Room kept above and below what is to be in sight (units).
const SIGHT: f32 = 12.0;

/// Weights move in steps of this much (of 100 to 900): no eye sees one, and the glyphs of a step are kept.
const WEIGHT_STEP: f32 = 2.0;
/// How a weight moves: quick, no bounce (text that swings past its weight reads as a flicker).
const WEIGHT_SPRING: Spring = Spring { response: 0.22, damping: 1.0 };

struct Weigh<'a> {
    t: f64,
    pressed: Option<u64>,
    weights: &'a mut HashMap<u64, Value>,
    seen: &'a mut FastSet<u64>,
}

/// Living type (D127): gives every text view with a weight (or one that firms up) its font at the weight it has
/// reached on the way to the one it should have, `held`: inside the control that shows pressed.
fn weigh<M>(v: &mut View<M>, sibling: usize, parent: u64, held: bool, w: &mut Weigh) {
    let path = path_of(v, sibling, parent);
    let held = held || w.pressed == Some(path);
    // Sizes picked for the screen: large text in the font's cut for large text (its optical size axis counts
    // in the units text sizes are given in, as on the web).
    if let Some(l) = &mut v.label
        && l.font.0.axes().iter().any(|a| &a.tag == b"opsz")
    {
        l.font = l.font.with(&[(*b"opsz", l.size)]);
    }
    if let Some(l) = &mut v.label
        && (l.weight.is_some() || l.firm != 0.0)
        && let Some(own) = l.font.0.value(b"wght")
    {
        let want = l.weight.unwrap_or(own) + if held { l.firm } else { 0.0 };
        if want.is_finite() {
            w.seen.insert(path);
            let value = w.weights.entry(path).or_insert_with(|| Value::new(want));
            if value.target() != want {
                value.retarget(want, WEIGHT_SPRING, w.t);
            }
            // Arrived once no further step can show (the spring has no overshoot): its long tail would keep
            // frames asked for that change nothing on screen.
            if !value.settled(w.t) && (value.at(w.t).0 - want).abs() < WEIGHT_STEP * 0.5 {
                value.set(want);
            }
            let now = if value.settled(w.t) { want } else { (value.at(w.t).0 / WEIGHT_STEP).round() * WEIGHT_STEP };
            if now != own {
                l.font = l.font.with(&[(*b"wght", now)]);
            }
        }
    }
    for (n, k) in v.children.iter_mut().enumerate() {
        weigh(k, n, path, held, w);
    }
}

fn flatten<M: Clone>(v: &View<M>, sibling: usize, cx: Ctx, line: &[u64], marks: &Rc<[Mark]>, fl: &mut Flat<M>) {
    // `layout` made one frame per view, in this same order.
    let (unit, f) = (fl.unit, fl.frames.get(fl.i).copied().unwrap_or_default());
    fl.i += 1;
    let path = path_of(v, sibling, cx.parent);
    let x = cx.x;
    // Pressed, it sinks in quickly (what it holds with it); let go, it springs back as the tree's spring says.
    let press = if fl.pressed == Some(path) { pressed_scale(f.w, f.h, unit) } else { 1.0 };
    let spring = if fl.dragged == Some(path) {
        Spring::NONE
    } else {
        v.spring.unwrap_or(if press < 1.0 { Spring::QUICK } else { cx.spring })
    };
    let opacity = cx.opacity * v.opacity;
    // Its centre in layout, and where its offset puts it (the offset moves what it holds with it).
    let c0 = [f.x + f.w * 0.5, f.y + f.h * 0.5];
    let c = [c0[0] + v.offset[0] * unit, c0[1] + v.offset[1] * unit];
    let centre = [c[0] * x.s + x.t[0], c[1] * x.s + x.t[1]];
    let scale = x.s * v.scale * press;
    // (Shared by all that hold it: the view, and what is kept of it for the next build.)
    let line: Rc<[u64]> = line.iter().copied().chain([path]).collect();
    // The label sits in the content box: offset from the view's centre, in unscaled pixels.
    let label = v.label.clone().map(|lb| {
        let [l, t, r, b] = v.padding.map(|p| p * unit);
        let cw = (f.w - l - r).max(0.0);
        let ch = (f.h - t - b).max(0.0);
        (lb, Rect::new(l - f.w * 0.5, t - f.h * 0.5, cw, ch))
    });
    let marks = match v.morph {
        Some(id) => marks.iter().copied().chain([Mark { id, root: path, unfold: v.unfold }]).collect(),
        None => marks.clone(),
    };
    let edge = [centre[0] - f.w * 0.5 * scale, centre[1]];
    // One that covers all lies over the whole screen, as the views it is in are moved and scaled.
    let (centre, size) = match v.cover {
        true => ([0, 1].map(|i: usize| along(fl.screen, i) * 0.5 * x.s + along(x.t, i)), fl.screen),
        false => (centre, [f.w, f.h]),
    };
    let fold = v.fold.map(|fold| Folded { fold, root: path, page: 0, at: edge }).or(cx.fold);
    let me = fl.out.len();
    fl.out.push(Item {
        path,
        key: v.key,
        centre,
        size,
        scale,
        opacity,
        spring,
        fill: v.fill,
        label,
        pixels: v.pixels.clone(),
        on_tap: v.on_tap.clone(),
        on_hold: v.on_hold.clone(),
        on_long: v.on_long.clone(),
        on_text: v.on_text.clone(),
        on_grip: v.on_grip.clone(),
        part: v.part,
        show: v.show,
        near: v.near,
        fold,
        on_drag: v.on_drag.clone(),
        across: v.across,
        inert: cx.inert || v.disabled,
        apart: cx.apart || v.apart,
        solid: v.solid,
        spill: 0.0,
        marks: marks.clone(),
        line: line.clone(),
        under: cx.under,
        list: cx.list,
        scroll: None,
    });
    // Children move with its offset and scale around its centre: p -> (c + (p - c0) * k) * s + t.
    let k = v.scale * press;
    let scrolls = v.scroll && v.axis != Axis::Stack;
    let child = Ctx {
        parent: path,
        x: Xform { s: x.s * k, t: [(c[0] - c0[0] * k) * x.s + x.t[0], (c[1] - c0[1] * k) * x.s + x.t[1]] },
        opacity,
        spring,
        under: if scrolls { Some(path) } else { cx.under },
        list: if v.lazy.is_some() { Some(path) } else { cx.list },
        inert: cx.inert || v.disabled,
        apart: cx.apart || v.apart,
        spill: if v.spill > 0.0 { Some((f.y + f.h, v.spill * unit)) } else { cx.spill },
        fold,
    };
    // A scrolling view's content ends after its last child and its own padding.
    let a = (v.axis == Axis::Column) as usize;
    let (start, len) = if a == 1 { (f.y, f.h) } else { (f.x, f.w) };
    let (lead, trail) = padding(v.padding, a);
    let mut end = start + lead * unit;
    for (n, ch) in v.children.iter().enumerate() {
        let r = fl.frames.get(fl.i).copied().unwrap_or_default();
        end = end.max(if a == 1 { r.y + r.h } else { r.x + r.w });
        flatten(ch, n, child, &line, &marks, fl);
    }
    if scrolls {
        let content = end + trail * unit - start;
        if let Some(it) = fl.out.get_mut(me) {
            it.scroll = Some((a, content - len, len));
            // (Half a pixel: two sums of the same sizes.)
            let past = child.spill.filter(|(foot, _)| a == 1 && cx.under.is_none() && (f.y + f.h - foot).abs() < 0.5);
            it.spill = past.map_or(0.0, |p| p.1);
        }
    }
}

/// A pair's value along axis `a` (0 across, 1 down).
fn along(v: [f32; 2], a: usize) -> f32 {
    let [x, y] = v;
    if a == 1 { y } else { x }
}

/// [`along`], to change it.
fn along_mut(v: &mut [f32; 2], a: usize) -> &mut f32 {
    let [x, y] = v;
    if a == 1 { y } else { x }
}

/// Padding `[left, top, right, bottom]` before and after along axis `a`.
fn padding(p: [f32; 4], a: usize) -> (f32, f32) {
    let [l, t, r, b] = p;
    if a == 1 { (t, b) } else { (l, r) }
}

/// [`padding`], to change it.
fn padding_mut(p: &mut [f32; 4], a: usize) -> (&mut f32, &mut f32) {
    let [l, t, r, b] = p;
    if a == 1 { (t, b) } else { (l, r) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use render::FontRef;

    const MS: u64 = 1_000_000;

    fn inter() -> FontRef {
        FontRef::new(
            text::Font::new(include_bytes!("../../../../data/fonts/inter/Inter-Regular.ttf").to_vec()).unwrap(),
        )
    }

    /// A list of cards; tapping one opens it (bigger), dragging one moves it while the finger is down.
    struct Cards {
        font: FontRef,
        names: Vec<&'static str>,
        open: Option<usize>,
        drag: Option<(usize, f32, f32)>,
        taps: u32,
        /// The dragged card asks for no spring itself (else it relies on the toolkit's rule for dragged views).
        own_spring: bool,
    }

    #[derive(Clone, Debug)]
    enum Msg {
        Tap(usize),
        Drag(usize, Drag),
    }

    impl App for Cards {
        type Msg = Msg;
        fn update(&mut self, m: Msg) {
            match m {
                Msg::Tap(i) => {
                    self.taps += 1;
                    self.open = if self.open == Some(i) { None } else { Some(i) };
                }
                Msg::Drag(i, d) => self.drag = if d.phase == Phase::End { None } else { Some((i, d.dx, d.dy)) },
            }
        }
        fn view(&self) -> View<Msg> {
            let cards = self.names.iter().enumerate().map(|(i, n)| {
                let h = if self.open == Some(i) { 120.0 } else { 40.0 };
                let mut v = column(vec![text(*n, &self.font, 14.0)])
                    .padding(8.0)
                    .height(Size::Fixed(h))
                    .fill([0.2, 0.3, 0.9, 1.0], 12.0, 4.0)
                    .key(i as u64 + 1)
                    .on_tap(Msg::Tap(i))
                    .on_drag(move |d| Msg::Drag(i, d));
                if let Some((j, dx, dy)) = self.drag
                    && j == i
                {
                    // Under the finger: follows it, with no spring.
                    v = v.scale(1.05).offset(dx, dy);
                    if self.own_spring {
                        v = v.spring(Spring::NONE);
                    }
                }
                v
            });
            column(cards.collect()).padding(10.0).spacing(10.0)
        }
    }

    fn ui() -> Ui<Cards> {
        let app = Cards {
            font: inter(),
            names: vec!["Phone", "Messages", "Camera"],
            open: None,
            drag: None,
            taps: 0,
            own_spring: true,
        };
        Ui::new(app, [360.0, 640.0], 1.0, Mode::Beautiful)
    }

    fn finger(x: f32, y: f32) -> Vec<input::Point> {
        vec![input::Point { id: 1, x, y, pressure: 1.0 }]
    }

    #[test]
    fn the_first_frame_makes_a_shadow_card_and_label_per_view() {
        let mut u = ui();
        // Drawn once, then nothing to draw until something changes.
        assert!(u.frame(0));
        assert!(!u.frame(MS));
        // 3 cards x (shadow, card, label), back to front in tree order.
        assert_eq!(u.scene.layers().count(), 9);
        let kinds: Vec<_> = u
            .scene
            .layers()
            .map(|(_, l)| match l.paint() {
                Paint::Shadow { .. } => 's',
                Paint::Card { .. } => 'c',
                Paint::Wash { .. } => 'w',
                Paint::Glass { .. } => 'l',
                Paint::Text { .. } => 't',
                Paint::Backdrop { .. } | Paint::Sky(_) => 'b',
                Paint::Group => 'g',
                Paint::Pixels(_) => 'p',
            })
            .collect();
        assert_eq!(kinds.iter().collect::<String>(), "sctsctsct");
        let card = u.scene.layers().nth(1).unwrap().1;
        assert_eq!((card.at, card.size), ([10.0, 10.0], [340.0, 40.0]));
        let label = u.scene.layers().nth(2).unwrap().1;
        assert_eq!(label.at, [18.0, 18.0]);
    }

    #[test]
    fn a_tap_changes_the_state_and_only_what_changed_moves() {
        let mut u = ui();
        u.frame(0);
        let versions: Vec<u64> = u.scene.layers().map(|(_, l)| l.version()).collect();
        // Tap "Messages" (y 60..100).
        u.touch(10 * MS, &finger(100.0, 80.0));
        u.touch(60 * MS, &[]);
        assert_eq!(u.app.taps, 1);
        assert_eq!(u.app.open, Some(1));
        // The frame after the tap starts the springs; later ones move along them.
        assert!(u.frame(70 * MS), "springs moving");
        u.frame(150 * MS);
        // Mid-way: the opened card grows, the one below moves down; the first card is untouched.
        let ls: Vec<_> = u.scene.layers().map(|(_, l)| l.clone()).collect();
        assert_eq!(ls[1].at, [10.0, 10.0]);
        assert_eq!(ls[1].version(), versions[1]);
        assert!(ls[4].size[1] > 40.0 && ls[4].size[1] < 120.0, "{:?}", ls[4].size);
        assert!(ls[7].at[1] > 110.0 && ls[7].at[1] < 190.0);
        // Labels keep their paint (only moved).
        assert_eq!(ls[8].version(), versions[8]);
        // Settled.
        // The settling frame is drawn; the one after it is not.
        assert!(u.frame(3000 * MS));
        assert!(!u.frame(3010 * MS));
        let ls: Vec<_> = u.scene.layers().map(|(_, l)| l.clone()).collect();
        assert_eq!(ls[4].size, [340.0, 120.0]);
        assert!((ls[7].at[1] - 190.0).abs() < 0.05, "{:?}", ls[7].at);
    }

    #[test]
    fn a_dragged_view_follows_the_finger_exactly_without_asking_and_springs_once_let_go() {
        let mut u = ui();
        u.app.own_spring = false;
        u.frame(0);
        u.touch(0, &finger(100.0, 30.0));
        for i in 1..=10u64 {
            u.touch(i * 8 * MS, &finger(100.0 + i as f32 * 8.0, 30.0));
        }
        // The frame right after the moves: under the finger already, not on its way there.
        u.frame(90 * MS);
        let card = u.scene.layers().nth(7).unwrap().1;
        assert_eq!((card.at, card.scale), ([90.0, 10.0], 1.05));
        // Let go: back to its place on the tree's spring, not in one jump.
        u.touch(96 * MS, &[]);
        u.frame(96 * MS);
        u.frame(112 * MS);
        let x = u.scene.layers().map(|(_, l)| l).find(|l| matches!(l.paint(), Paint::Card { .. }) && l.at[1] == 10.0);
        assert!(x.is_some_and(|l| l.at[0] > 10.5), "springs back: {:?}", x.map(|l| l.at));
    }

    #[test]
    fn a_drag_follows_the_finger_and_a_release_hands_over_its_velocity() {
        let mut u = ui();
        u.frame(0);
        u.touch(0, &finger(100.0, 30.0));
        for i in 1..=10u64 {
            u.touch(i * 8 * MS, &finger(100.0 + i as f32 * 8.0, 30.0));
        }
        assert_eq!(u.app.drag.map(|d| d.0), Some(0));
        assert_eq!(u.app.taps, 0);
        // Under the finger at once (spring NONE): moved by the drag, scaled up.
        u.frame(90 * MS);
        // Lifted: drawn over the other cards (its shadow, card and label last), while dragged and until at rest.
        let card = u.scene.layers().nth(7).unwrap().1;
        assert_eq!((card.at, card.scale), ([90.0, 10.0], 1.05));
        assert_eq!(u.scene.layers().nth(1).unwrap().1.at, [10.0, 60.0], "the next card is first now");
        // Its label goes with it (at rest at x 18, 8 px into the card): the offset moves what it holds.
        let label = u.scene.layers().nth(8).unwrap().1;
        let (lc, cc) = (label.at[0] + label.size[0] * 0.5, card.at[0] + card.size[0] * 0.5);
        let rest = (18.0 + label.size[0] * 0.5) - 180.0;
        assert!((lc - cc - rest * 1.05).abs() < 0.01, "label centre {lc}, card centre {cc}");
        let first = |u: &Ui<Cards>| u.scene.layers().map(|(_, l)| l.clone()).collect::<Vec<_>>();
        u.touch(96 * MS, &[]);
        assert_eq!(u.app.drag, None);
        // Released moving right at 1000 px/s: the card's spring starts with that velocity, so it swings on to the
        // right before coming back to its place.
        u.frame(96 * MS);
        // The dragged card: the one on the first row.
        let x = |u: &Ui<Cards>| {
            let card = |l: &&render::Layer| matches!(l.paint(), Paint::Card { .. }) && l.at[1] == 10.0;
            u.scene.layers().map(|(_, l)| l).find(card).unwrap().at[0]
        };
        let mut max = 0.0f32;
        for i in 0..40 {
            u.frame(96 * MS + i * 8 * MS);
            max = max.max(x(&u));
        }
        assert!(max > 100.0, "swung to {max}");
        assert_eq!(first(&u)[7].at[0], x(&u), "still lifted while it swings back");
        u.frame(5000 * MS);
        u.frame(5010 * MS);
        assert!((x(&u) - 10.0).abs() < 0.05);
        assert_eq!(first(&u)[1].at, [10.0, 10.0], "at rest: back in its place in the order");
    }

    #[test]
    fn removed_views_fade_out_and_new_ones_fade_in_as_one_group_layer() {
        let mut u = ui();
        u.frame(0);
        let group =
            |u: &Ui<Cards>| u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Group)).map(|(_, l)| l.clone());
        u.app.names.remove(0);
        u.send(Msg::Tap(5));
        u.frame(10 * MS);
        // Keys are index + 1 here: keys 1 and 2 stay (their labels repainted), key 3's three layers leave in a group
        // (D35), on top: this frame they still show on their own while its cache is painted, from the next one only
        // through it.
        assert_eq!(u.scene.layers().count(), 10);
        let g = group(&u).unwrap();
        assert!(!g.live && g.opacity == 1.0);
        let gid = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Group)).unwrap().0;
        let members: Vec<_> = u.scene.members(gid).map(|(_, l)| l.opacity).collect();
        assert_eq!(members, [1.0; 3]);
        assert_eq!(u.scene.layers().nth(6).unwrap().0, gid, "the group sits under its members, over the rest");
        u.frame(26 * MS);
        assert!(group(&u).unwrap().live);
        u.frame(100 * MS);
        let g = group(&u).unwrap();
        assert!(g.opacity < 1.0 && g.opacity > 0.0, "fading out: {}", g.opacity);
        assert!(u.scene.members(gid).all(|(_, l)| l.opacity == 1.0), "members stay as they are");
        // Its box holds them on screen: the card and its shadow below it.
        let card = u.scene.members(gid).map(|(_, l)| l.shown(Mode::Beautiful)).reduce(|a, b| a.union(&b)).unwrap();
        let card = card.intersect(&Rect::new(0.0, 0.0, 360.0, 640.0));
        assert!(card.h > 40.0);
        assert!(Rect::new(g.at[0], g.at[1], g.size[0], g.size[1]).contains(&card));
        assert!(u.frame(200 * MS));
        u.frame(3000 * MS);
        assert_eq!(u.scene.layers().count(), 6);
        u.app.names.push("Store");
        u.send(Msg::Tap(5));
        u.frame(3010 * MS);
        // Arriving: made at their own opacity, shown only through the group, which stays at 0 for one more frame
        // (its cache is painted then, a frame ahead).
        assert_eq!(u.scene.layers().count(), 10);
        let g = group(&u).unwrap();
        assert!(g.live && g.opacity == 0.0);
        assert_eq!(u.scene.layers().last().unwrap().1.opacity, 1.0);
        u.frame(3026 * MS);
        assert_eq!(group(&u).unwrap().opacity, 0.0);
        u.frame(3100 * MS);
        let o = group(&u).unwrap().opacity;
        assert!(o > 0.0 && o < 1.0, "fading in: {o}");
        // Faded in, the group stays whole while nothing in it changes: composed as one layer, recorded as its
        // members (it shows their pixels).
        u.frame(6000 * MS);
        u.frame(6016 * MS);
        let g = group(&u).unwrap();
        assert!(g.live && g.opacity == 1.0);
        let gid = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Group)).unwrap().0;
        let rest = u.scene.record();
        assert!(rest.iter().all(|d| d.id != gid) && u.scene.members(gid).all(|(m, _)| rest.iter().any(|d| d.id == m)));
        // A change inside splits it into its members: only what changed is damaged.
        u.app.names[2] = "Shop";
        u.send(Msg::Tap(5));
        u.frame(6032 * MS);
        assert!(group(&u).is_none());
        assert_eq!(u.scene.layers().count(), 9);
        assert!(u.scene.layers().all(|(_, l)| l.group.is_none() && l.opacity == 1.0));
        let dmg = render::damage(&rest, &u.scene.record(), Rect::new(0.0, 0.0, 360.0, 640.0));
        let label = u.scene.layers().last().unwrap().1.bounds();
        assert!(dmg.len() == 1 && dmg[0].contains(&label.inner()) && dmg[0].area() < label.area() * 2.0, "{dmg:?}");
    }

    #[test]
    fn shadows_move_away_from_the_light_without_a_new_layout() {
        let mut u = ui();
        u.frame(0);
        u.frame(3000 * MS);
        let shadow = |u: &Ui<Cards>| {
            let (_, l) = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Shadow { .. })).unwrap();
            (l.at, l.paint().clone())
        };
        let (at, paint) = shadow(&u);
        let Paint::Shadow { blur, .. } = paint else { unreachable!() };
        // Light from straight above, then from the right: the shadow goes left by as much as it dropped.
        u.set_light([0.0, -1.0]);
        u.frame(3016 * MS);
        u.frame(4000 * MS);
        let (above, _) = shadow(&u);
        // A new reading: the light glides there, a step each frame (a sensor measures more slowly than the
        // screen draws), and the frames keep coming until it is there.
        u.set_light([1.0, 0.0]);
        assert!(u.frame(4016 * MS), "a turn of the light is a frame to draw");
        let mid = u.scene.light;
        assert!(mid[0] > 0.0 && mid[0] < 0.9 && mid[1] < 0.0 && mid[0].hypot(mid[1]) <= 1.001);
        assert!(u.frame(4032 * MS));
        u.frame(5000 * MS);
        u.frame(5016 * MS);
        assert!(!u.frame(5032 * MS), "there: nothing more to draw");
        let (right, _) = shadow(&u);
        let k = 0.6 * blur / -render::LIGHT[1];
        assert!((above[0] - at[0] + 0.45 * k).abs() < 0.01, "{at:?} -> {above:?}");
        assert!((right[0] - above[0] + k).abs() < 0.01 && (right[1] - above[1] + k).abs() < 0.01, "{right:?}");
        assert!(!u.dirty, "nothing was laid out again");
    }

    /// A button whose label is semibold while it is on, and firms up under the finger (D127).
    struct Living(bool, FontRef);
    impl App for Living {
        type Msg = ();
        fn update(&mut self, _: ()) {
            self.0 = !self.0;
        }
        fn view(&self) -> View<()> {
            let label = text("Wi-Fi", &self.1, 16.0).weight(if self.0 { 600.0 } else { 400.0 }).firm(80.0).key(3);
            let button = column(vec![label]).size(200.0, 60.0).fill([0.2, 0.2, 0.2, 1.0], 12.0, 0.0).on_tap(()).key(2);
            column(vec![button, text("Plain", &self.1, 30.0).key(4)]).padding(20.0).key(1)
        }
    }

    #[test]
    fn a_weight_moves_on_a_spring_and_a_label_firms_up_under_the_finger() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../data/fonts/inter/InterVariable.ttf");
        let font = FontRef::new(text::Font::new(std::fs::read(p).unwrap()).unwrap());
        let mut u = Ui::new(Living(false, font), [360.0, 640.0], 1.0, Mode::Beautiful);
        let set = |u: &Ui<Living>, s: &str| {
            let found = u.scene.layers().find_map(|(_, l)| match l.paint() {
                Paint::Text { text, font, .. } if text == s => Some((font.0.value(b"wght").unwrap(), l.size[0])),
                _ => None,
            });
            found.unwrap()
        };
        u.frame(0);
        assert!((set(&u, "Wi-Fi").0 - 400.0).abs() < 0.1);
        assert!(!u.frame(16 * MS), "at rest nothing moves");
        // Large text is set in the font's cut for its size; text without a weight keeps the font's own.
        let plain = u.scene.layers().find_map(|(_, l)| match l.paint() {
            Paint::Text { text, font, .. } if text == "Plain" => Some(font.clone()),
            _ => None,
        });
        let plain = plain.unwrap();
        assert!(
            (plain.0.value(b"opsz").unwrap() - 30.0).abs() < 0.1
                && plain.0.value(b"wght").is_some_and(|w| (w - 400.0).abs() < 0.1)
        );
        // Switched on: the weight is on its way a frame later, and there within half a second.
        u.send(());
        u.frame(32 * MS);
        assert!(u.frame(80 * MS), "frames keep coming while it moves");
        let mid = set(&u, "Wi-Fi").0;
        assert!(mid > 400.0 && mid < 600.0, "{mid}");
        // It rests as soon as no step is left to show, not at the end of the spring's long tail.
        u.frame(360 * MS);
        u.frame(376 * MS);
        assert!((set(&u, "Wi-Fi").0 - 600.0).abs() < 0.1);
        assert!(!u.frame(392 * MS), "and rests");
        // A finger on the button: its label firms up, and lets go again when the finger lifts off it.
        u.touch(1000 * MS, &finger(100.0, 50.0));
        u.frame(1000 * MS);
        u.frame(1400 * MS);
        u.frame(1416 * MS);
        assert!((set(&u, "Wi-Fi").0 - 680.0).abs() < 0.1);
        u.touch(1500 * MS, &finger(100.0, 400.0));
        u.touch(1516 * MS, &[]);
        u.frame(1520 * MS);
        u.frame(2200 * MS);
        u.frame(2216 * MS);
        assert!((set(&u, "Wi-Fi").0 - 600.0).abs() < 0.1);
        // A font that is not variable: weights ask nothing of it.
        let mut fixed = Ui::new(Living(true, inter()), [360.0, 640.0], 1.0, Mode::Beautiful);
        fixed.frame(0);
        assert!(!fixed.frame(16 * MS) && fixed.weights.is_empty());
    }

    /// A pane of glass that comes and goes (D121).
    /// A small icon; a tap opens the window it stands for (the same morph id), another tap closes it.
    struct Opens(bool, FontRef);
    impl App for Opens {
        type Msg = ();
        fn update(&mut self, _: ()) {
            self.0 = !self.0;
        }
        fn view(&self) -> View<()> {
            let icon = column(vec![]).size(60.0, 60.0).fill([0.2, 0.4, 0.9, 1.0], 14.0, 0.0).morph(7).key(2);
            let home = column(vec![icon]).padding_each(20.0, 500.0, 0.0, 0.0).key(1);
            let mut layers = vec![home];
            if self.0 {
                let rows = column(vec![text("Mail", &self.1, 30.0).key(4)]).scroll().grow(1.0).key(5);
                let window = column(vec![rows]).padding(20.0).fill([0.1, 0.1, 0.1, 1.0], 0.0, 0.0).morph(7).key(3);
                layers.push(window);
            }
            stack(layers).key(9)
        }
    }

    #[test]
    fn a_window_grows_out_of_its_icon_and_shrinks_back_into_it() {
        let mut u = Ui::new(Opens(false, inter()), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        let fill = |u: &Ui<Opens>| {
            let dark = |l: &render::Layer| matches!(l.paint(), Paint::Card { color, .. } if color[0] < 0.15);
            u.scene.layers().find(|(_, l)| dark(l)).map(|(_, l)| (l.at, l.size, l.scale, l.opacity))
        };
        let centre = |(at, size, ..): ([f32; 2], [f32; 2], f32, f32)| [at[0] + size[0] * 0.5, at[1] + size[1] * 0.5];
        u.send(());
        u.frame(16 * MS);
        // It starts on the icon (centre 50, 530), at the icon's width (60 of 360), unseen; no group: it moves.
        let w = fill(&u).unwrap();
        assert!(!u.scene.layers().any(|(_, l)| matches!(l.paint(), Paint::Group)));
        assert!((centre(w)[0] - 50.0).abs() < 1.0 && (centre(w)[1] - 530.0).abs() < 1.0, "{w:?}");
        assert!((w.2 - 60.0 / 360.0).abs() < 0.01 && w.3 < 0.05, "{w:?}");
        // What scrolls inside it is cut off where the small window ends, not where the full one will.
        let clip = |u: &Ui<Opens>| {
            u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Text { .. })).and_then(|(_, l)| l.clip)
        };
        let c = clip(&u).unwrap();
        assert!(c.w < 60.0 && c.h < 110.0 && c.y > 470.0, "{c:?}");
        // On its way it is in between, and catchable: its layers are live.
        u.frame(120 * MS);
        let mid = fill(&u).unwrap();
        assert!(mid.2 > 0.2 && mid.2 < 1.0 && centre(mid)[1] < 530.0 && centre(mid)[1] > 320.0, "{mid:?}");
        assert!(mid.2 < 0.44 || mid.3 == 1.0, "solid once it is a third of the way: {mid:?}");
        u.frame(2000 * MS);
        u.frame(2016 * MS);
        let open = fill(&u).unwrap();
        assert!(centre(open) == [180.0, 320.0] && open.2 == 1.0 && open.3 == 1.0, "{open:?}");
        assert_eq!(clip(&u), Some(Rect::new(20.0, 20.0, 320.0, 600.0)));
        assert!(!u.frame(2032 * MS));
        // Closed: it goes back into the icon, fading, and is gone when it is there.
        u.send(());
        u.frame(2100 * MS);
        u.frame(2200 * MS);
        let back = fill(&u).unwrap();
        let c = clip(&u).unwrap();
        assert!(c.w < 319.0 && c.w > 50.0 && c.y > 20.5, "the clip shrinks with it: {c:?}");
        assert!(u.leaving(), "what it shows is still needed");
        // Still solid at half its size: a page on its way, not a ghost over the home.
        assert!(back.2 < 1.0 && back.2 > 0.45 && back.3 == 1.0 && centre(back)[1] > 320.0, "{back:?}");
        u.frame(2700 * MS);
        if let Some(end) = fill(&u) {
            assert!((centre(end)[1] - 530.0).abs() < 4.0 && end.2 < 0.2, "{end:?}");
        }
        u.frame(5000 * MS);
        u.frame(5016 * MS);
        assert!(fill(&u).is_none());
        assert!(!u.leaving());
        // The icon itself never moves into the window, also when it leaves as the window comes.
        let icon = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Card { color, .. } if color[2] > 0.8));
        assert!(icon.is_some_and(|(_, l)| l.scale == 1.0 && l.size == [60.0, 60.0]));
        // In the plain look nothing moves: it is there, and then not.
        let mut plain = Ui::new(Opens(false, inter()), [360.0, 640.0], 1.0, Mode::Minimal);
        plain.frame(0);
        plain.send(());
        plain.frame(16 * MS);
        let w = plain.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Card { color, .. } if color[0] < 0.15));
        assert!(w.is_some_and(|(_, l)| l.scale == 1.0 && l.opacity == 1.0));
    }

    /// Three rows as wide as the page one of them opens (the list stays under it, unseen); pages have glass on them.
    struct Rows(Option<u64>, FontRef, Vec<u64>);
    impl App for Rows {
        type Msg = u64;
        fn update(&mut self, m: u64) {
            self.2.push(m);
            self.0 = (m > 0).then_some(m);
        }
        fn view(&self) -> View<u64> {
            let words = |s: &str, k: u64| text(s, &self.1, 16.0).key(k);
            let row = |i: u64| {
                let v = column(vec![words("Row", 1)]).height(Size::Fixed(60.0)).fill([0.2, 0.4, 0.9, 1.0], 12.0, 0.0);
                v.unfold(i).key(i).on_tap(i)
            };
            let list = column((1..4).map(row).collect()).spacing(10.0).padding(20.0).cross(Cross::Stretch).key(1);
            let list = list.opacity(if self.0.is_some() { 0.0 } else { 1.0 });
            let page = self.0.map(|i| {
                let bar = column(vec![words("Bar", 2)]).glass([1.0, 1.0, 1.0, 0.2], 10.0, 12.0, 8.0).key(3);
                let page = column(vec![words("Page", 1), bar]).grow(1.0).glass([0.1, 0.1, 0.1, 0.5], 24.0, 12.0, 8.0);
                column(vec![page.unfold(i).key(4)]).padding(20.0).cross(Cross::Stretch).key(2)
            });
            stack([Some(list), page].into_iter().flatten().collect()).key(9)
        }
    }

    #[test]
    fn a_page_as_wide_as_its_row_opens_out_of_it_like_a_box_and_closes_into_it() {
        let mut u = Ui::new(Rows(None, inter(), vec![]), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        // The page's card (24 round), and the picture of what is on it.
        let card = |u: &Ui<Rows>| {
            let big = |l: &render::Layer| matches!(l.paint(), Paint::Glass { radius, .. } if *radius == 24.0);
            u.scene.layers().find(|(_, l)| big(l)).map(|(_, l)| l.clone())
        };
        let picture = |u: &Ui<Rows>| {
            u.scene
                .layers()
                .find(|(_, l)| matches!(l.paint(), Paint::Group) && l.clip.is_some())
                .map(|(_, l)| l.clone())
        };
        let boxed = |l: &render::Layer| Rect::new(l.at[0], l.at[1], l.size[0], l.size[1]);
        // Row 2: 20, 90, 320 x 60. The page: 20, 20, 320 x 600.
        u.send(2);
        for t in [16, 32, 48] {
            u.frame(t * MS);
        }
        let first = card(&u).unwrap();
        let b = boxed(&first);
        // The list goes only once the page is on its way.
        let mut late = Ui::new(Rows(None, inter(), vec![]), [360.0, 640.0], 1.0, Mode::Beautiful);
        late.frame(0);
        let row = |u: &Ui<Rows>| u.scene.layers().next().unwrap().1.opacity;
        late.send(2);
        late.frame(16 * MS);
        let group = late.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Group)).unwrap().0;
        for t in 2..30 {
            late.waiting(&[group]);
            late.frame(t * 16 * MS);
            assert_eq!(row(&late), 1.0, "frame {t}");
        }
        for t in 30..60 {
            late.waiting(&[]);
            late.frame(t * 16 * MS);
        }
        assert!(row(&late) < 0.05);
        assert!(first.group.is_none() && b.x == 20.0 && b.w == 320.0, "{b:?}");
        assert!(b.y > 80.0 && b.h > 59.0 && b.h < 110.0 && first.opacity < 0.4, "{b:?} {}", first.opacity);
        u.frame(140 * MS);
        let (mid, held) = (card(&u).unwrap(), picture(&u).unwrap());
        let b = boxed(&mid);
        assert!(b.h > 150.0 && b.h < 590.0 && b.y > 20.0 && b.y < 90.0, "on its way: {b:?}");
        // What it holds hangs from the box's top at its own size, cut off where the box ends.
        let c = held.clip.unwrap();
        // (Half a pixel of slack beside its words counts as hanging out.)
        let off = [c.x - b.x, c.y - b.y, c.w - b.w, c.h - b.h];
        // (So does the shadow of its bar: 6 pixels to each side.)
        assert!(off.iter().all(|d| d.abs() < 14.0) && (held.scale, held.opacity) == (1.0, 1.0), "{c:?} {b:?}");
        let words = |u: &Ui<Rows>| {
            let of = |l: &render::Layer| matches!(l.paint(), Paint::Text { text, .. } if text == "Page");
            u.scene.layers().find(|(_, l)| of(l)).unwrap().1.at[1]
        };
        assert!((words(&u) - b.y).abs() < 0.6, "{} {b:?}", words(&u));
        // Turned round half way, it goes back from where it is, no jump.
        u.send(0);
        u.frame(141 * MS);
        let back = boxed(&card(&u).unwrap());
        assert!((back.h - b.h).abs() < 25.0, "{b:?} {back:?}");
        u.frame(3000 * MS);
        u.frame(3016 * MS);
        assert!(card(&u).is_none() && !u.scene.layers().any(|(_, l)| matches!(l.paint(), Paint::Group)));
        // Open and at rest: glass at its place, nothing in a picture.
        u.send(3);
        for t in [4000, 4016, 4032, 7000, 7016, 7032] {
            u.frame(t * MS);
        }
        let open = card(&u).unwrap();
        assert_eq!((boxed(&open), open.opacity), (Rect::new(20.0, 20.0, 320.0, 600.0), 1.0));
        assert!(u.scene.layers().all(|(_, l)| l.group.is_none()));
        // The unseen list under it takes no finger.
        u.touch(7100 * MS, &[input::Point { id: 1, x: 100.0, y: 200.0, pressure: 1.0 }]);
        u.touch(7150 * MS, &[]);
        assert_eq!(u.app.2, [2, 0, 3]);
        // Closed: into row 3 (20, 160), and gone.
        u.send(0);
        for t in [8000, 8016, 8032, 8200] {
            u.frame(t * MS);
        }
        let b = boxed(&card(&u).unwrap());
        assert!(b.h < 500.0 && b.y > 30.0 && b.y < 160.5, "{b:?}");
        u.frame(11_000 * MS);
        u.frame(11_016 * MS);
        assert!(card(&u).is_none() && u.scene.layers().all(|(_, l)| l.group.is_none() && l.opacity == 1.0));
        // In the plain look it is there at once.
        let mut plain = Ui::new(Rows(None, inter(), vec![]), [360.0, 640.0], 1.0, Mode::Minimal);
        plain.frame(0);
        plain.send(1);
        plain.frame(16 * MS);
        assert_eq!(boxed(&card(&plain).unwrap()), Rect::new(20.0, 20.0, 320.0, 600.0));
    }

    /// An icon and the page of glass panes it opens: one thing.
    struct Page(bool, FontRef);
    impl App for Page {
        type Msg = ();
        fn update(&mut self, _: ()) {
            self.0 = !self.0;
        }
        fn view(&self) -> View<()> {
            let icon = column(vec![]).size(60.0, 60.0).fill([0.2, 0.4, 0.9, 1.0], 14.0, 0.0).morph(7).key(2);
            let home = column(vec![icon]).padding_each(20.0, 500.0, 0.0, 0.0).key(1);
            let row = |k: u64| {
                column(vec![text("Wi-Fi", &self.1, 14.0).key(k + 1)])
                    .height(Size::Fixed(60.0))
                    .glass([1.0, 1.0, 1.0, 0.1], 20.0, 12.0, 8.0)
                    .key(k)
            };
            let page = column(vec![row(10), row(20)]).spacing(10.0).padding(20.0).cross(Cross::Stretch).morph(7).key(3);
            stack(if self.0 { vec![home, page] } else { vec![home] }).key(9)
        }
    }

    #[test]
    fn a_page_with_glass_is_carried_out_of_its_icon_as_one_picture() {
        let mut u = Ui::new(Page(false, inter()), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u.send(());
        let group = |u: &Ui<Page>| {
            let g = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Group));
            g.map(|(id, l)| (l.at, l.size, l.scale, l.opacity, l.live, u.scene.version_of(id, l)))
        };
        u.frame(10 * MS);
        // Its picture is painted where the page will be; then it shows, small and on the icon (the page is 360
        // wide and centred on 180, 320; the icon 60 wide at 50, 530).
        let painted = group(&u).unwrap();
        u.frame(26 * MS);
        u.frame(42 * MS);
        let first = group(&u).unwrap();
        let centre = |g: &([f32; 2], [f32; 2], f32, f32, bool, u64)| [g.0[0] + g.1[0] * 0.5, g.0[1] + g.1[1] * 0.5];
        assert!(first.4 && (first.2 - 60.0 / 360.0).abs() < 0.05 && first.3 < 0.15, "{first:?}");
        // Every point is on the line from the one point that stays (24, 572: the page's frame scaled onto the
        // icon's) to its own place, as far along as the picture's size says.
        let on_the_way = |g: &([f32; 2], [f32; 2], f32, f32, bool, u64)| {
            let (b, c) = (centre(&painted), centre(g));
            let want = [24.0 + (b[0] - 24.0) * g.2, 572.0 + (b[1] - 572.0) * g.2];
            (c[0] - want[0]).abs() < 0.5 && (c[1] - want[1]).abs() < 0.5
        };
        assert!(on_the_way(&first), "{first:?} {painted:?}");
        // On the way: larger, solid, and the same picture (nothing painted anew, no glass made).
        u.frame(150 * MS);
        let mid = group(&u).unwrap();
        assert!(mid.2 > first.2 + 0.1 && mid.2 < 1.0 && mid.3 > 0.9 && on_the_way(&mid), "{mid:?}");
        assert_eq!((mid.1, mid.5), (painted.1, painted.5), "one picture all the way");
        // There (its spring swings a little past: that is there too): the picture gives way to the panes
        // themselves at once, glass again, where they belong.
        let mut at = 150;
        while group(&u).is_some() && at < 1000 {
            at += 16;
            u.frame(at * MS);
        }
        assert!(at < 450, "the panes are glass when the picture has arrived, not when its spring rests: {at}");
        u.frame(3000 * MS);
        u.frame(3016 * MS);
        assert!(group(&u).is_none());
        let pane = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Glass { .. })).unwrap().1;
        assert!(pane.group.is_none() && pane.opacity == 1.0 && pane.at == [20.0, 20.0], "{:?}", pane.at);
        // Closed: carried back into the icon as one picture, and gone.
        u.send(());
        u.frame(3100 * MS);
        u.frame(3116 * MS);
        u.frame(3132 * MS);
        u.frame(3250 * MS);
        let back = group(&u).unwrap();
        assert!(back.2 < 1.0 && centre(&back)[1] > centre(&painted)[1], "{back:?}");
        u.frame(6000 * MS);
        u.frame(6016 * MS);
        assert!(group(&u).is_none() && !u.leaving());
    }

    struct Pane(bool, FontRef);
    impl App for Pane {
        type Msg = ();
        fn update(&mut self, _: ()) {
            self.0 = !self.0;
        }
        fn view(&self) -> View<()> {
            let pane = column(vec![text("Today", &self.1, 14.0).key(3)])
                .size(200.0, 80.0)
                .glass([1.0, 1.0, 1.0, 0.1], 20.0, 12.0, 8.0)
                .key(2);
            column(if self.0 { vec![pane] } else { vec![] }).padding(20.0).key(1)
        }
    }

    #[test]
    fn glass_that_faded_in_is_glass_again_not_a_group_picture() {
        let mut u = Ui::new(Pane(false, inter()), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u.send(());
        u.frame(10 * MS);
        let group = |u: &Ui<Pane>| u.scene.layers().any(|(_, l)| matches!(l.paint(), Paint::Group));
        assert!(group(&u), "it fades in as a group (D35)");
        u.frame(26 * MS);
        u.frame(3000 * MS);
        u.frame(3016 * MS);
        // At rest a group would stay whole, but its picture shows glass as a card of its tint: it splits.
        assert!(!group(&u));
        let pane = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Glass { .. })).unwrap().1;
        assert!(pane.group.is_none() && pane.opacity == 1.0);
    }

    #[test]
    fn glass_is_back_when_the_fade_looks_done_not_when_its_spring_rests() {
        let mut u = Ui::new(Pane(false, inter()), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u.send(());
        let group = |u: &Ui<Pane>| u.scene.layers().any(|(_, l)| matches!(l.paint(), Paint::Group));
        let mut split = None;
        for i in 1..200u64 {
            u.frame(i * 16 * MS);
            if i > 1 && !group(&u) {
                split = Some(i * 16);
                break;
            }
        }
        // The spring takes over a second to rest; the eye sees the fade done long before.
        let at = split.expect("the group splits");
        assert!(at <= 700, "split after {at} ms");
        let pane = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Glass { .. })).unwrap().1;
        assert!(pane.group.is_none() && pane.opacity == 1.0, "no step in opacity at the split");
    }

    #[test]
    fn a_group_the_renderer_still_paints_ahead_waits_to_fade() {
        let mut u = ui();
        u.frame(0);
        u.app.names.remove(0);
        u.send(Msg::Tap(5));
        u.frame(10 * MS);
        let gid = u.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Group)).unwrap().0;
        let shown = |u: &Ui<Cards>| u.scene.get(gid).map(|l| (l.live, l.opacity));
        // The renderer reports it not ready (D36): it stays hidden, its members showing on their own, frames coming.
        for i in 1..=5 {
            u.waiting(&[gid]);
            assert!(u.frame((10 + 16 * i) * MS));
            assert_eq!(shown(&u), Some((false, 1.0)));
        }
        // Ready: it goes live and fades from then.
        u.waiting(&[]);
        u.frame(106 * MS);
        assert_eq!(shown(&u), Some((true, 1.0)));
        u.frame(200 * MS);
        assert!(shown(&u).unwrap().1 < 1.0);
    }

    /// A card and its text in colours of the app's state.
    struct Swatch {
        font: FontRef,
        fill: [f32; 4],
        ink: [f32; 4],
    }

    impl App for Swatch {
        type Msg = ();
        fn update(&mut self, _: ()) {}
        fn view(&self) -> View<()> {
            column(vec![text("Colour", &self.font, 16.0).color(self.ink)])
                .padding(12.0)
                .fill(self.fill, 12.0, 4.0)
                .key(1)
        }
    }

    #[test]
    fn a_colour_change_is_painted_ahead_then_the_old_paint_fades_out_over_the_new() {
        let (blue, red, green) = ([0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
        let (white, black) = ([1.0; 4], [0.0, 0.0, 0.0, 1.0]);
        let mut u = Ui::new(Swatch { font: inter(), fill: blue, ink: white }, [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        assert_eq!(u.scene.layers().count(), 3, "shadow, card, label");
        let color = |l: &render::Layer| color_of(l.paint()).unwrap();
        let layers = |u: &Ui<Swatch>| u.scene.layers().map(|(id, l)| (id, l.clone())).collect::<Vec<_>>();
        let was = layers(&u);
        u.with(|a| (a.fill, a.ink) = (red, black));
        assert!(u.frame(10 * MS));
        // The new paints are hidden layers right under the old ones, which show as before and are not repainted.
        let ls = layers(&u);
        assert_eq!(ls.len(), 5);
        let look = |l: &render::Layer| (color(l), l.opacity);
        assert_eq!((look(&ls[1].1), look(&ls[2].1)), ((red, 0.0), (blue, 1.0)));
        assert_eq!((look(&ls[3].1), look(&ls[4].1)), ((black, 0.0), (white, 1.0)));
        assert_eq!((ls[1].1.at, ls[1].1.size), (ls[2].1.at, ls[2].1.size));
        assert_eq!((ls[2].0, ls[2].1.version()), (was[1].0, was[1].1.version()), "the old card is as it was");
        // While the renderer has one of them still to paint, nothing changes, and the frames keep coming.
        u.waiting(&[ls[3].0]);
        assert!(u.frame(20 * MS));
        assert_eq!(
            layers(&u).iter().skip(1).map(|(_, l)| look(l)).collect::<Vec<_>>(),
            ls.iter().skip(1).map(|(_, l)| look(l)).collect::<Vec<_>>()
        );
        // Ready: they take the places in one frame that paints nothing (every layer is the version it was).
        u.waiting(&[]);
        assert!(u.frame(30 * MS));
        let swapped = layers(&u);
        assert_eq!(swapped.len(), 5);
        assert_eq!((look(&swapped[1].1), color(&swapped[2].1)), ((red, 1.0), blue));
        assert_eq!((look(&swapped[3].1), color(&swapped[4].1)), ((black, 1.0), white));
        assert!(swapped.iter().zip(&ls).all(|(a, b)| a.0 == b.0 && a.1.version() == b.1.version()));
        // Half-way: the old colour fading, nothing repainted.
        u.frame(180 * MS);
        let mid = layers(&u);
        assert!(mid[2].1.opacity > 0.05 && mid[2].1.opacity < 0.95, "{}", mid[2].1.opacity);
        assert!(mid.iter().zip(&ls).all(|(a, b)| a.1.version() == b.1.version()));
        // Changed again in flight: made ready the same way, under what shows.
        u.with(|a| a.fill = green);
        u.frame(190 * MS);
        let again = layers(&u);
        assert_eq!(again.len(), 6);
        assert_eq!((look(&again[1].1), color(&again[2].1), color(&again[3].1)), ((green, 0.0), red, blue));
        // Taken back before it was ready: nothing is in the making any more.
        u.with(|a| a.fill = red);
        u.frame(200 * MS);
        assert_eq!(layers(&u).len(), 5);
        // And changed for good: the layer that showed fades over the new one; the older fade ends.
        u.with(|a| a.fill = green);
        u.frame(210 * MS);
        u.frame(220 * MS);
        let last = layers(&u);
        assert_eq!(last.len(), 5);
        assert_eq!((look(&last[1].1), color(&last[2].1)), ((green, 1.0), red));
        // Settled: the old paints go.
        assert!(u.frame(3000 * MS));
        u.frame(3010 * MS);
        assert_eq!(u.scene.layers().count(), 3);
        assert!(!u.frame(3020 * MS));
    }

    /// A header over a long scrolling list (a lazy one, or the same rows all built); tapping a row counts it.
    struct Inbox {
        font: FontRef,
        lazy: bool,
        tapped: Vec<usize>,
    }

    impl App for Inbox {
        type Msg = usize;
        fn update(&mut self, m: usize) {
            self.tapped.push(m);
        }
        fn view(&self) -> View<usize> {
            let font = self.font.clone();
            let row = move |i: usize| {
                column(vec![text(format!("Message {i}"), &font, 16.0)]).padding(12.0).fill([0.2; 4], 8.0, 0.0).on_tap(i)
            };
            let list = if self.lazy {
                list(1000, 60.0, row)
            } else {
                column((0..1000).map(|i| row(i).key(i as u64).height(Size::Fixed(52.0))).collect()).scroll()
            };
            column(vec![text("Inbox", &self.font, 24.0).height(Size::Fixed(40.0)), list.spacing(8.0).key(7).grow(1.0)])
                .padding_each(0.0, 100.0, 0.0, 0.0)
        }
    }

    fn inbox(lazy: bool) -> Ui<Inbox> {
        Ui::new(Inbox { font: inter(), lazy, tapped: vec![] }, [360.0, 640.0], 1.0, Mode::Beautiful)
    }

    /// The list's viewport: below the header (100 + 40) to the bottom.
    const VIEWPORT: Rect = Rect::new(0.0, 140.0, 360.0, 500.0);

    /// A finger from y0 to y1 over `ms` (a sample every 8 ms), lifted at the end.
    fn swipe<A: App>(u: &mut Ui<A>, t0: u64, y0: f32, y1: f32, ms: u64) -> u64 {
        let n = ms / 8;
        for i in 0..=n {
            let y = y0 + (y1 - y0) * i as f32 / n as f32;
            u.touch((t0 + i * 8) * MS, &finger(180.0, y));
            u.frame((t0 + i * 8) * MS);
        }
        u.touch((t0 + n * 8) * MS, &[]);
        t0 + n * 8
    }

    #[test]
    fn a_list_follows_the_finger_then_glides_and_shows_rows_only_in_its_viewport() {
        let mut u = inbox(false);
        u.frame(0);
        // 200 px up, slowly: the content follows the finger (less the slop it took to start a drag).
        let n = 50;
        for i in 0..=n {
            u.touch(i * 16 * MS, &finger(180.0, 500.0 - 4.0 * i as f32));
            u.frame(i * 16 * MS);
        }
        let held = u.scrolled(7).unwrap();
        assert!(held > 180.0 && held <= 200.0, "{held}");
        assert!(u.following(), "a finger is down and moving");
        // Every row's layer is clipped to the viewport and placed on whole pixels.
        let rows: Vec<_> = u.scene.layers().filter(|(_, l)| l.clip.is_some()).map(|(_, l)| l.clone()).collect();
        assert!(!rows.is_empty());
        for l in &rows {
            assert_eq!(l.clip, Some(VIEWPORT));
            assert_eq!(l.at[1].fract(), 0.0, "{:?}", l.at);
        }
        // Lifted moving: it glides on and comes to rest further down, then stops drawing.
        let end = swipe(&mut u, 2000, 500.0, 300.0, 80);
        assert!(!u.following(), "lifted: the glide follows no finger");
        let released = u.scrolled(7).unwrap();
        assert!(u.frame((end + 100) * MS));
        let later = u.scrolled(7).unwrap();
        assert!(later > released + 100.0, "{released} -> {later}");
        u.frame((end + 6000) * MS);
        assert!(!u.frame((end + 6100) * MS));
        assert!(u.scrolled(7).unwrap() > later);
    }

    #[test]
    fn a_lazy_list_builds_only_the_rows_near_its_viewport_and_matches_the_full_one() {
        let (mut lazy, mut full) = (inbox(true), inbox(false));
        lazy.frame(0);
        full.frame(0);
        let rows = |u: &Ui<Inbox>| u.scene.layers().filter(|(_, l)| l.clip.is_some()).count();
        // The viewport and half of it ahead each way (before the first layout, the screen's length: 640 px):
        // 16 rows of 60 at the start (2 layers each).
        assert!(rows(&lazy) <= 2 * 16, "{}", rows(&lazy));
        assert_eq!(rows(&full), 2000);
        // Far down the list after a few flings: still a handful of rows, at the same places as the full list.
        let mut t = 0;
        for _ in 0..4 {
            t = swipe(&mut lazy, t, 600.0, 200.0, 64);
            swipe(&mut full, t - 64, 600.0, 200.0, 64);
            t += 300;
            lazy.frame(t * MS);
            full.frame(t * MS);
        }
        let pos = lazy.scrolled(7).unwrap();
        assert!(pos > 2000.0, "{pos}");
        assert!((pos - full.scrolled(7).unwrap()).abs() < 0.01);
        // 500 px and 250 ahead each way: at most 18 rows of 60.
        assert!(rows(&lazy) <= 2 * 18, "{}", rows(&lazy));
        let shown = |u: &Ui<Inbox>| {
            let mut v: Vec<(String, i32)> = u
                .scene
                .layers()
                .filter(|(_, l)| l.clip.is_some_and(|c| c.intersects(&l.bounds())))
                .filter_map(|(_, l)| match l.paint() {
                    Paint::Text { text, .. } => Some((text.clone(), l.at[1] as i32)),
                    _ => None,
                })
                .collect();
            v.sort();
            v
        };
        assert_eq!(shown(&lazy), shown(&full));
        // Rows that came in as it scrolled were there at once (no fade).
        assert!(lazy.scene.layers().all(|(_, l)| l.opacity == 1.0));
        // A rebuild measures only text it has not seen: none here.
        let seen = lazy.texts.misses;
        lazy.with(|_| {});
        lazy.frame(t * MS);
        assert_eq!(lazy.texts.misses, seen);
    }

    #[test]
    fn a_touch_stops_a_gliding_list_without_tapping_the_row_under_it_and_a_tap_at_rest_taps() {
        let mut u = inbox(true);
        u.frame(0);
        let end = swipe(&mut u, 0, 600.0, 200.0, 64);
        u.frame((end + 50) * MS);
        u.touch((end + 50) * MS, &finger(180.0, 400.0));
        let stopped = u.scrolled(7).unwrap();
        u.touch((end + 100) * MS, &[]);
        u.frame((end + 100) * MS);
        assert!(u.app.tapped.is_empty());
        u.frame((end + 200) * MS);
        assert!(!u.frame((end + 400) * MS));
        // (On the whole pixel nearest to where it was stopped.)
        assert_eq!(u.scrolled(7).unwrap(), stopped.round());
        // Now at rest: a tap hits the row under the finger (where it is scrolled to), not a hidden one.
        u.touch((end + 500) * MS, &finger(180.0, 400.0));
        u.touch((end + 550) * MS, &[]);
        let row = ((400.0 - 140.0 + stopped) / 60.0) as usize;
        assert_eq!(u.app.tapped, vec![row]);
        // A row scrolled up under the header is not hit there.
        u.touch((end + 700) * MS, &finger(180.0, 120.0));
        u.touch((end + 750) * MS, &[]);
        assert_eq!(u.app.tapped.len(), 1);
    }

    #[test]
    fn a_pressed_view_sinks_in_without_a_repaint_and_springs_back_when_let_go() {
        let mut u = ui();
        u.frame(0);
        let card = |u: &Ui<Cards>, n: usize| u.scene.layers().nth(n).unwrap().1.clone();
        let painted = card(&u, 4).version();
        // A finger on "Messages" (its card is layer 4, its label 5): it sinks in quickly, 2 units a side at most.
        u.touch(10 * MS, &finger(100.0, 80.0));
        assert!(u.frame(10 * MS));
        u.frame(400 * MS);
        let k = pressed_scale(340.0, 40.0, 1.0);
        assert!((k - (1.0 - 4.0 / 340.0)).abs() < 1e-6);
        assert!((card(&u, 4).scale - k).abs() < 1e-3, "{}", card(&u, 4).scale);
        assert!((card(&u, 5).scale - k).abs() < 1e-3, "the label sinks with it");
        assert_eq!(card(&u, 4).version(), painted, "only its scale changed: no repaint");
        assert_eq!(card(&u, 1).scale, 1.0, "the others stay");
        // Let go (a tap): it opens and springs back to full size.
        u.touch(450 * MS, &[]);
        assert_eq!(u.app.open, Some(1));
        u.frame(460 * MS);
        u.frame(4000 * MS);
        assert_eq!(card(&u, 4).scale, 1.0);
        // Held too long to tap: let go, nothing tapped, back to full size.
        u.touch(5000 * MS, &finger(100.0, 20.0));
        u.frame(5000 * MS);
        u.frame(5400 * MS);
        assert!(card(&u, 1).scale < 1.0);
        u.touch(5600 * MS, &[]);
        u.frame(5600 * MS);
        u.frame(9000 * MS);
        assert_eq!((u.app.taps, card(&u, 1).scale), (1, 1.0));
        // A finger that drags lets go of the press.
        u.touch(10_000 * MS, &finger(100.0, 20.0));
        u.frame(10_000 * MS);
        u.touch(10_016 * MS, &finger(130.0, 20.0));
        assert!(u.press.is_none());
    }

    /// A window-sized card that is tapped, with a button on it.
    struct Sheet;

    impl App for Sheet {
        type Msg = u8;
        fn update(&mut self, _: u8) {}
        fn view(&self) -> View<u8> {
            let button = row(vec![]).width(Size::Fixed(120.0)).height(Size::Fixed(48.0)).fill([0.9; 4], 12.0, 0.0);
            column(vec![button.on_tap(1)]).padding(20.0).grow(1.0).fill([0.2; 4], 16.0, 0.0).on_tap(0)
        }
    }

    #[test]
    fn a_surface_does_not_sink_when_pressed_but_a_control_on_it_does() {
        let mut u = Ui::new(Sheet, [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        let pressed = |u: &Ui<Sheet>| u.items.iter().filter(|it| it.scale < 1.0).count();
        u.touch(10 * MS, &finger(300.0, 400.0));
        u.frame(20 * MS);
        assert_eq!(pressed(&u), 0);
        u.touch(30 * MS, &[]);
        u.frame(40 * MS);
        u.touch(1000 * MS, &finger(60.0, 40.0));
        u.frame(1010 * MS);
        assert_eq!(pressed(&u), 1, "the button");
    }

    /// A list of tappable rows with a bar over its foot (solid, or not), a button in the bar.
    struct Barred(FontRef, bool, Vec<u32>);

    impl App for Barred {
        type Msg = u32;
        fn update(&mut self, m: u32) {
            self.2.push(m);
        }
        fn view(&self) -> View<u32> {
            let list = column((0..40).map(|i| column(vec![]).height(Size::Fixed(50.0)).on_tap(i)).collect()).scroll();
            let button = text("Go", &self.0, 15.0).size(60.0, 50.0).on_tap(100);
            let mut bar = row(vec![button]).height(Size::Fixed(50.0)).fill([0.5; 4], 0.0, 0.0);
            bar.solid = self.1;
            stack(vec![list.grow(1.0).key(1), column(vec![spacer().grow(1.0), bar]).grow(1.0)])
        }
    }

    #[test]
    fn a_finger_on_a_bar_reaches_nothing_behind_it_and_beside_it_the_list() {
        let run = |solid: bool| {
            let mut u = Ui::new(Barred(inter(), solid, vec![]), [300.0, 400.0], 1.0, Mode::Minimal);
            u.frame(0);
            // On the bar beside its button, on the button, on the list above the bar.
            for (i, (x, y)) in [(200.0, 375.0), (30.0, 375.0), (200.0, 225.0)].into_iter().enumerate() {
                let t = (i as u64 + 1) * 1000 * MS;
                u.touch(t, &[input::Point { id: 1, x, y, pressure: 1.0 }]);
                u.touch(t + 50 * MS, &[]);
                u.frame(t + 60 * MS);
            }
            // A drag that starts on the bar, then one on the list.
            let mut at = vec![];
            for (i, y0) in [375.0f32, 300.0].into_iter().enumerate() {
                let t = (i as u64 + 10) * 1000 * MS;
                for k in 0..10u64 {
                    u.touch(
                        t + k * 16 * MS,
                        &[input::Point { id: 1, x: 200.0, y: y0 - 15.0 * k as f32, pressure: 1.0 }],
                    );
                }
                u.touch(t + 400 * MS, &[]);
                u.frame(t + 500 * MS);
                at.push(u.scrolled(1).unwrap() > 20.0);
            }
            (u.app.2.clone(), at)
        };
        assert_eq!(run(true), (vec![100, 4], vec![false, true]));
        assert_eq!(run(false), (vec![7, 100, 4], vec![true, true]), "a plain pane lets both through");
    }

    /// A list down to the foot of a view, or ending above it.
    struct Spilling(f32);

    impl App for Spilling {
        type Msg = ();
        fn update(&mut self, _: ()) {}
        fn view(&self) -> View<()> {
            let rows = (0..40).map(|_| column(vec![]).height(Size::Fixed(50.0)).fill([0.5; 4], 0.0, 0.0)).collect();
            let list = column(rows).scroll().grow(1.0).key(1);
            let page = column(vec![list]).padding_each(0.0, 0.0, 0.0, self.0).grow(1.0).spill(30.0);
            column(vec![page, spacer().height(Size::Fixed(40.0))])
        }
    }

    #[test]
    fn a_list_that_reaches_the_foot_shows_past_it_and_one_that_does_not_ends_where_it_ends() {
        for (above, foot) in [(0.0, 390.0), (10.0, 350.0)] {
            let mut u = Ui::new(Spilling(above), [300.0, 400.0], 1.0, Mode::Minimal);
            u.frame(0);
            let clip = u.scene.layers().find_map(|(_, l)| l.clip).unwrap();
            assert_eq!((clip.y, clip.y + clip.h), (0.0, foot));
        }
    }

    /// A tappable card with a disabled button on it, whose label wants taps of its own.
    struct Off(Vec<u8>);

    impl App for Off {
        type Msg = u8;
        fn update(&mut self, m: u8) {
            self.0.push(m);
        }
        fn view(&self) -> View<u8> {
            let label = row(vec![]).size(40.0, 20.0).on_tap(3).on_hold(4);
            let button = column(vec![label]).size(120.0, 48.0).fill([0.9; 4], 12.0, 0.0).on_tap(1).disabled(true);
            column(vec![button]).padding(20.0).grow(1.0).fill([0.2; 4], 16.0, 0.0).on_tap(0)
        }
    }

    #[test]
    fn a_disabled_control_swallows_taps_holds_and_the_press_and_nothing_behind_gets_them() {
        let mut u = Ui::new(Off(vec![]), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        // On the button's edge, then on the label inside it (held long enough to repeat).
        for (x, y) in [(130.0, 60.0), (30.0, 25.0)] {
            u.touch(1000 * MS, &finger(x, y));
            u.frame(1010 * MS);
            assert!(u.press.is_none(), "no press look");
            u.frame(2000 * MS);
            u.touch(2010 * MS, &[]);
            u.frame(2020 * MS);
        }
        assert!(u.app.0.is_empty(), "nothing sent, not even the card's tap behind it: {:?}", u.app.0);
        u.touch(3000 * MS, &finger(300.0, 400.0));
        u.touch(3050 * MS, &[]);
        u.frame(3060 * MS);
        assert_eq!(u.app.0, [0], "the card itself still takes taps");
    }

    /// A key whose app says that message 9 made something big land.
    struct Lands(Option<style::Motion>);

    impl App for Lands {
        type Msg = u8;
        fn update(&mut self, m: u8) {
            self.0 = (m == 9).then_some(style::Motion::SpatialSlow);
        }
        fn view(&self) -> View<u8> {
            column(vec![row(vec![]).size(80.0, 60.0).fill([0.9; 4], 8.0, 0.0).on_tap(1).on_hold(2)])
        }
        fn feel(&mut self) -> Option<style::Motion> {
            self.0.take()
        }
    }

    #[test]
    fn a_control_ticks_a_hold_is_felt_once_a_page_is_not_and_the_app_can_say_what_landed() {
        use style::Motion;
        let mut u = Ui::new(Sheet, [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        assert_eq!(u.take_feel(), None);
        // The page takes the tap and is no control.
        u.touch(10 * MS, &finger(300.0, 400.0));
        u.touch(60 * MS, &[]);
        u.frame(70 * MS);
        assert_eq!(u.take_feel(), None, "a page");
        u.touch(1000 * MS, &finger(60.0, 40.0));
        assert_eq!(u.take_feel(), None, "not at the touch: when the tap is taken");
        u.touch(1060 * MS, &[]);
        assert_eq!(u.take_feel(), Some(Motion::SpatialFast), "the button");
        assert_eq!(u.take_feel(), None, "once");

        let mut u = Ui::new(Lands(None), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u.touch(2000 * MS, &finger(40.0, 30.0));
        let mut felt = vec![];
        for t in (2016..2000 + 450 + 3 * 70).step_by(16) {
            u.frame(t * MS);
            felt.extend(u.take_feel());
        }
        u.touch(2700 * MS, &[]);
        felt.extend(u.take_feel());
        assert_eq!(felt, [Motion::Spatial], "the hold when it takes; not its repeats, not the lift");
        // The heaviest of what happened between two frames is felt.
        u.touch(4000 * MS, &finger(40.0, 30.0));
        u.touch(4060 * MS, &[]);
        u.send(9);
        assert_eq!(u.take_feel(), Some(Motion::SpatialSlow));
    }

    #[test]
    fn a_colour_that_changes_with_every_frame_is_shown_on_the_way() {
        let app = Swatch { font: inter(), fill: [0.0, 0.0, 0.0, 1.0], ink: [1.0; 4] };
        let mut u = Ui::new(app, [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        for k in 1..=20u64 {
            u.with(|a| a.fill = [k as f32 / 20.0, 0.0, 0.0, 1.0]);
            u.frame(k * 16 * MS);
        }
        // The card in full view under any fading one: at most a few frames behind.
        let reds = u.scene.layers().filter(|(_, l)| matches!(l.paint(), Paint::Card { .. }) && l.opacity == 1.0);
        let most = reds.map(|(_, l)| color_of(l.paint()).unwrap()[0]).fold(0.0, f32::max);
        assert!(most >= 0.85, "{most}");
    }

    #[test]
    fn a_screen_that_goes_off_lets_go_of_what_the_finger_holds() {
        let mut u = Ui::new(Lands(None), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u.touch(2000 * MS, &finger(40.0, 30.0));
        assert!(u.frame(2016 * MS), "a held key keeps the frames coming");
        u.cancel_touch();
        assert!(u.tap.is_none() && u.hold.is_none() && u.press.is_none());
        assert!((0..100).any(|k| !u.frame((2032 + k * 16) * MS)), "and they end");
        // The next touch is one of its own.
        u.touch(9000 * MS, &finger(40.0, 30.0));
        assert!(u.tap.is_some());
        // A list pulled along stays where it was let go of.
        let mut u = parts();
        u.touch(1000 * MS, &finger(150.0, 400.0));
        u.touch(1016 * MS, &finger(150.0, 300.0));
        assert!(u.following);
        u.cancel_touch();
        assert!(!u.following && u.drag.is_none() && u.pulled_to.is_none());
        assert!((0..200).any(|k| !u.frame((1032 + k * 16) * MS)));
    }

    /// A key that repeats: tap = one; held = one after the wait, then one per repeat, and no tap at the lift.
    struct Key(Vec<u8>);

    impl App for Key {
        type Msg = u8;
        fn update(&mut self, m: u8) {
            self.0.push(m);
        }
        fn view(&self) -> View<u8> {
            column(vec![row(vec![]).size(80.0, 60.0).fill([0.9; 4], 8.0, 0.0).on_tap(1).on_hold(2)])
        }
    }

    #[test]
    fn a_held_key_repeats_and_does_not_tap_too() {
        let mut u = Ui::new(Key(vec![]), [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u.touch(1000 * MS, &finger(40.0, 30.0));
        u.touch(1100 * MS, &[]);
        u.frame(1110 * MS);
        assert_eq!(u.app.0, [1], "a tap");
        u.touch(2000 * MS, &finger(40.0, 30.0));
        assert!(u.frame(2100 * MS), "frames keep coming while it may repeat");
        assert!(u.app.0.len() == 1);
        let mut t = 2100;
        while t < 2000 + 450 + 3 * 70 + 10 {
            t += 16;
            u.frame(t * MS);
        }
        assert_eq!(u.app.0, [1, 2, 2, 2, 2], "after the wait, then each repeat");
        u.touch(t * MS, &[]);
        u.frame((t + 16) * MS);
        assert_eq!(u.app.0.len(), 5, "no tap at the lift");
    }

    #[test]
    fn in_a_list_a_press_shows_only_once_the_finger_stays_and_a_scroll_never_shows_it() {
        let mut u = inbox(true);
        u.frame(0);
        let pressed = |u: &Ui<Inbox>| u.items.iter().filter(|it| it.on_tap.is_some() && it.scale < 1.0).count();
        u.touch(1000 * MS, &finger(180.0, 400.0));
        assert!(u.frame(1010 * MS), "frames keep coming while the press waits");
        assert_eq!(pressed(&u), 0);
        u.frame(1100 * MS);
        assert_eq!(pressed(&u), 1, "the row under the finger");
        u.touch(1150 * MS, &[]);
        u.frame(1150 * MS);
        assert_eq!((pressed(&u), u.app.tapped.len()), (0, 1));
        // A scroll starting on a row: the finger moves before the wait is out, so no row ever shows pressed.
        let n = 10;
        for i in 0..=n {
            let t = 3000 + i * 8;
            u.touch(t * MS, &finger(180.0, 500.0 - 30.0 * i as f32));
            u.frame(t * MS);
            assert_eq!(pressed(&u), 0);
        }
        u.touch((3000 + n * 8) * MS, &[]);
    }

    #[test]
    fn pulled_past_its_start_a_list_springs_back() {
        let mut u = inbox(true);
        u.frame(0);
        for i in 0..=30u64 {
            u.touch(i * 16 * MS, &finger(180.0, 200.0 + 10.0 * i as f32));
            u.frame(i * 16 * MS);
        }
        let pulled = u.scrolled(7).unwrap();
        assert!(pulled < -40.0 && pulled > -290.0, "{pulled}");
        u.touch(500 * MS, &[]);
        u.frame(600 * MS);
        assert!(u.scrolled(7).unwrap() > pulled);
        u.frame(3000 * MS);
        assert!(u.scrolled(7).unwrap().abs() < 0.05);
    }

    /// Rows in a list, a title that folds as it scrolls, and what a long press opened: a menu near the row.
    struct Parts {
        font: FontRef,
        menu: Option<u64>,
        got: Vec<u64>,
    }

    impl App for Parts {
        type Msg = u64;
        fn update(&mut self, m: u64) {
            self.got.push(m);
            if m >= 100 {
                self.menu = Some(m - 100);
            }
        }
        fn view(&self) -> View<u64> {
            let row = |i: u64| {
                let r = column(vec![]).height(Size::Fixed(50.0)).fill([0.2, 0.2, 0.2, 1.0], 10.0, 0.0);
                r.on_tap(i).on_long(100 + i).unfold(i + 1).key(i)
            };
            let list =
                column((0..40).map(row).collect()).scroll().padding_each(0.0, 80.0, 0.0, 0.0).grow(1.0).key(1000);
            let fold = Fold { by: 40.0, to: [20.0, -30.0], scale: 0.5, fade: 20.0, opacity: [1.0, 0.0] };
            let title = text("Title", &self.font, 30.0).key(1001).fold(fold);
            let back = Fold { by: 40.0, to: [0.0; 2], scale: 1.0, fade: 0.0, opacity: [0.0, 1.0] };
            let bar = column(vec![]).height(Size::Fixed(40.0)).fill([0.5; 4], 0.0, 0.0).solid().key(1002).fold(back);
            let mut all = vec![list, column(vec![bar, title, spacer()]).grow(1.0)];
            if let Some(i) = self.menu {
                all.push(column(vec![]).wash([0.0, 0.0, 0.0, 0.5]).cover().key(1003));
                let menu = column(vec![text("Copy", &self.font, 16.0)])
                    .size(200.0, 180.0)
                    .fill([0.9; 4], 10.0, 0.0)
                    .near(i + 1)
                    .key(1004);
                all.push(column(vec![menu]).cross(Cross::Start).grow(1.0));
            }
            column(vec![stack(all).grow(1.0)]).padding(20.0)
        }
    }

    fn parts() -> Ui<Parts> {
        let app = Parts { font: inter(), menu: None, got: vec![] };
        let mut u = Ui::new(app, [300.0, 500.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u
    }

    /// A page in place of another, and a small thing in place of another.
    struct Turn(u64, u64, FontRef);

    impl App for Turn {
        type Msg = ();
        fn update(&mut self, _: ()) {}
        fn view(&self) -> View<()> {
            let words = |k: u64| column(vec![text("a", &self.2, 20.0), text("b", &self.2, 20.0)]).key(k).apart();
            let page = words(self.0).grow(1.0).spring(Spring::QUICK);
            column(vec![page, words(100 + self.1).height(Size::Fixed(60.0))]).cross(Cross::Stretch)
        }
    }

    #[test]
    fn a_page_that_takes_anothers_place_is_asked_for_and_both_go_by_its_own_spring() {
        let turn = |to: (u64, u64)| {
            let mut u = Ui::new(Turn(1, 1, inter()), [300.0, 500.0], 1.0, Mode::Beautiful);
            u.frame(0);
            u.with(|a| (a.0, a.1) = to);
            u.frame(1000 * MS);
            u
        };
        let u = turn((2, 1));
        assert_eq!(u.groups.len(), 2);
        assert!(u.box_waits() && u.groups.iter().all(|g| g.asked && g.spring == Spring::QUICK));
        assert!(!turn((1, 2)).box_waits(), "a small thing waits for room: nothing else may stop for it");
    }

    #[test]
    fn frames_go_on_while_layers_wait_to_be_painted_and_stop_after() {
        let mut u = parts();
        let still = |u: &mut Ui<Parts>, from: u64| (0..200).any(|k| !u.frame((from + k * 16) * MS));
        assert!(still(&mut u, 1000));
        let id = u.scene.layers().next().unwrap().0;
        u.waiting(&[id]);
        assert!(!still(&mut u, 5000));
        u.waiting(&[]);
        assert!(still(&mut u, 9000));
    }

    #[test]
    fn a_long_press_is_told_once_and_its_menu_comes_where_the_row_is() {
        let mut u = parts();
        // Row 1: from y 20 + 80 + 50.
        u.touch(1000 * MS, &finger(150.0, 170.0));
        for k in 0..100 {
            u.frame((1000 + k * 16) * MS);
        }
        // The menu's picture is asked for at once, and the veil comes with it, not before it.
        let mut w = parts();
        w.with(|a| a.menu = Some(1));
        w.frame(1000 * MS);
        let veil =
            |w: &Ui<Parts>| w.scene.layers().find(|(_, l)| matches!(l.paint(), Paint::Wash { .. })).unwrap().1.opacity;
        assert!(w.box_waits());
        let group = w.groups[0].id;
        for k in 1..10 {
            w.waiting(&[group]);
            w.frame((1000 + k * 16) * MS);
        }
        assert_eq!((w.box_waits(), veil(&w)), (true, 0.0));
        w.waiting(&[]);
        for k in 10..40 {
            w.frame((1000 + k * 16) * MS);
        }
        assert!(!w.box_waits() && veil(&w) > 0.5);
        // The finger goes on, far: the list does not scroll under the menu, and lifting is no tap.
        u.touch(2700 * MS, &finger(150.0, 60.0));
        u.touch(2716 * MS, &finger(150.0, 30.0));
        u.touch(2732 * MS, &[]);
        u.frame(2740 * MS);
        assert_eq!((u.app.got.as_slice(), u.scrolled(1000)), (&[101][..], Some(0.0)));
        let r = |u: &Ui<Parts>, k| u.rect(k).map(|r| [r.x, r.y, r.w, r.h]).unwrap();
        assert_eq!(r(&u, 1004), [20.0, 150.0, 200.0, 180.0]);
        assert_eq!(r(&u, 1003), [0.0, 0.0, 300.0, 500.0], "the veil covers the screen");
        // A row near the foot: the menu stays inside the page.
        u.with(|a| a.menu = Some(6));
        u.frame(6000 * MS);
        assert_eq!(r(&u, 1004), [20.0, 300.0, 200.0, 180.0]);
        // A short press is still a tap.
        let mut u = parts();
        u.touch(1000 * MS, &finger(150.0, 170.0));
        u.touch(1100 * MS, &[]);
        assert_eq!(u.app.got, [1]);
    }

    #[test]
    fn a_title_folds_with_the_scrolled_page_and_a_bar_not_there_yet_takes_no_finger() {
        let mut u = parts();
        let of = |u: &Ui<Parts>, k: u64, role: Role| {
            let path = u.items.iter().find(|it| it.key == Some(k)).unwrap().path;
            let l = u.scene.get(u.live[&(path, role)].id).unwrap();
            (l.at, l.scale, l.opacity, l.size[0])
        };
        let (at, k, o, w) = of(&u, 1001, Role::Label);
        assert_eq!((k, o, of(&u, 1002, Role::Fill).2), (1.0, 1.0, 0.0));
        // A drag that starts where the bar will be scrolls the page.
        for i in 0..10u64 {
            u.touch((1000 + i * 16) * MS, &finger(150.0, 40.0 - i as f32 - if i > 0 { 20.0 } else { 0.0 }));
            u.frame((1001 + i * 16) * MS);
        }
        let pos = u.scrolled(1000).unwrap();
        assert!(pos > 0.0 && pos < 20.0, "{pos}");
        let (now, k, o, _) = of(&u, 1001, Role::Label);
        let p = pos / 40.0;
        assert!((k - (1.0 - 0.5 * p)).abs() < 1e-3 && o == 1.0, "{k} {o} at {pos}");
        assert!(now[1] < at[1]);
        assert!((of(&u, 1002, Role::Fill).2 - p).abs() < 1e-3);
        for i in 0..20u64 {
            u.touch((1200 + i * 16) * MS, &finger(150.0, 10.0 - i as f32 * 10.0));
        }
        u.frame(1600 * MS);
        let (end, k, o, _) = of(&u, 1001, Role::Label);
        assert!((k - 0.5).abs() < 1e-6 && o == 0.0 && of(&u, 1002, Role::Fill).2 == 1.0);
        // Its left edge is 20 further, whatever its size.
        assert!((end[0] + w * 0.25 - (at[0] + 20.0)).abs() < 0.6, "{end:?} {at:?}");
    }

    #[test]
    fn cards_with_round_corners_are_lit_and_a_turning_light_paints_none_anew() {
        let mut u = parts();
        let cards = |u: &Ui<Parts>| -> Vec<(render::LayerId, u64)> {
            let l = u.scene.layers().filter(|(_, l)| matches!(l.paint(), Paint::Card { lit: true, .. }));
            l.map(|(id, l)| (id, l.version())).collect()
        };
        let before = cards(&u);
        assert!(before.len() > 5);
        u.set_light([1.0, 0.0]);
        let mut t = 1000;
        while u.frame(t * MS) {
            t += 16;
            assert!(t < 9000, "it comes to rest");
        }
        assert_eq!((u.scene.light, cards(&u)), ([1.0, 0.0], before));
    }

    /// A long text that scrolls, with a cursor, a mark over its words and a grip at the mark's end.
    struct Written(String, usize, FontRef, Align);

    impl App for Written {
        type Msg = (usize, char);
        fn update(&mut self, m: (usize, char)) {
            self.1 = m.0;
        }
        fn view(&self) -> View<Self::Msg> {
            let cursor = row(vec![]).width(Size::Fixed(2.0)).fill([1.0; 4], 1.0, 0.0).at_char(self.1).key(9);
            let knob = row(vec![]).size(40.0, 60.0).on_grip(|b| (b, 'g')).key(11);
            let grip = stack(vec![knob]).width(Size::Fixed(40.0)).at_char(self.1).key(10);
            let mut t = text(self.0.clone(), &self.2, 16.0).key(8).padding(10.0).align(self.3);
            t.children = vec![cursor.show(self.1 as u64)];
            t.children.extend((0..3).map(|i| row(vec![]).over_chars(5, self.1, i).key(20 + u64::from(i))));
            t.children.push(grip);
            let t = t.on_text(|b, p| (b, if p == Press::Tap { 't' } else { 'l' }));
            column(vec![column(vec![t]).scroll().grow(1.0)])
        }
    }

    #[test]
    fn a_cursor_is_in_its_text_is_found_by_a_finger_and_kept_in_sight() {
        let words = "some words to wrap ".repeat(60).trim_end().to_string();
        for align in [Align::Start, Align::Center, Align::End] {
            for at in [0, 7, 200, words.len()] {
                let mut u = Ui::new(Written(words.clone(), 0, inter(), align), [300.0, 400.0], 1.0, Mode::Beautiful);
                u.frame(0);
                let top = u.rect(9).unwrap();
                assert!((top.y - 10.0).abs() < 0.1 && top.h > 15.0, "{top:?}");
                assert!(align != Align::Start || top.x >= 9.0 && top.x < 12.0);
                let tall = u.rect(8).unwrap().h;
                u.with(|a| a.1 = at);
                u.frame(1000 * MS);
                u.frame(4000 * MS);
                let item = |k| u.items.iter().find(|it| it.key == Some(k)).unwrap();
                let r = u.seen(item(9));
                assert!(r.y >= 0.0 && r.y + r.h <= 400.0, "{at}: {r:?}");
                assert_eq!(u.char_in(item(8), r.x + 1.0, r.y + r.h * 0.5), at, "{align:?}");
                // What stands in a text takes no room of its own.
                assert_eq!(u.rect(8).unwrap().h, tall);
            }
        }
    }

    #[test]
    fn a_grip_moves_the_cursor_and_a_mark_covers_the_words() {
        let finger = |x: f32, y: f32| [input::Point { id: 0, x, y, pressure: 1.0 }];
        let words = "some words to wrap ".repeat(9);
        let mut u = Ui::new(Written(words.clone(), 0, inter(), Align::Start), [300.0, 400.0], 1.0, Mode::Beautiful);
        u.frame(0);
        let line = u.rect(9).unwrap().h;
        // A tap on the third line.
        u.touch(100 * MS, &finger(100.0, 10.0 + line * 2.5));
        u.touch(140 * MS, &[]);
        u.frame(200 * MS);
        let at = u.app().1;
        let c = u.rect(9).unwrap();
        assert!((c.y - 10.0 - line * 2.0).abs() < 1.0 && (c.x - 100.0).abs() < 12.0, "{at} {c:?}");
        let marks = [20, 21, 22].map(|k| u.rect(k).unwrap());
        assert_eq!(marks.map(|r| (r.h / line).round() as i32), [1, 1, 1]);
        assert!((marks[1].w - 280.0).abs() < 0.1 && (marks[2].x + marks[2].w - c.x - 1.0).abs() < 1.0);
        // The grip's knob, held under the line, goes a line up with the finger.
        let k = u.rect(11).unwrap();
        let (x, y) = (k.x + 20.0, k.y + 50.0);
        u.touch(300 * MS, &finger(x, y));
        for i in 1..=10 {
            u.touch((300 + i * 16) * MS, &finger(x, y - line * i as f32 / 10.0));
            u.frame((300 + i * 16) * MS);
        }
        u.touch(500 * MS, &[]);
        u.frame(520 * MS);
        let now = u.rect(9).unwrap();
        assert!((now.y - 10.0 - line).abs() < 1.0 && (now.x - c.x).abs() < 12.0, "{c:?} to {now:?}");
    }

    /// Three texts that are one in parts, a cursor in the part it is in, with a grip.
    struct Cut(usize, FontRef);

    const PARTS: [&str; 3] = ["one two", "three four", "five six"];

    impl App for Cut {
        type Msg = usize;
        fn update(&mut self, m: usize) {
            self.0 = m;
        }
        fn view(&self) -> View<usize> {
            let mut from = 0;
            let parts = PARTS.iter().map(|w| {
                let mut t = text(*w, &self.1, 16.0).part(from).spring(Spring::NONE);
                if let Some(at) = self.0.checked_sub(from).filter(|a| *a <= w.len()) {
                    let knob = row(vec![]).size(40.0, 60.0).on_grip(|b| b).key(11);
                    let bar = row(vec![]).width(Size::Fixed(2.0)).fill([1.0; 4], 1.0, 0.0).at_char(at).key(9);
                    t.children = vec![bar, stack(vec![knob]).width(Size::Fixed(40.0)).at_char(at)];
                }
                // (The line's end lies between them.)
                from += w.len() + 1;
                t
            });
            let whole = column(parts.collect()).padding(10.0).height(Size::Fixed(300.0));
            column(vec![whole.on_text(|b, _| b)])
        }
    }

    #[test]
    fn a_text_in_parts_is_one_for_a_finger_and_a_grip() {
        let finger = |x: f32, y: f32| [input::Point { id: 0, x, y, pressure: 1.0 }];
        let mut u = Ui::new(Cut(0, inter()), [300.0, 400.0], 1.0, Mode::Beautiful);
        u.frame(0);
        let line = u.rect(9).unwrap().h;
        // Over the first, in the second and the third, and in the room under all.
        for (i, (x, y, at)) in
            [(11.0, 2.0, 0), (11.0, 10.0 + line * 1.5, 8), (290.0, 10.0 + line * 2.5, 27), (290.0, 280.0, 27)]
                .into_iter()
                .enumerate()
        {
            let t = 100 * (i as u64 + 1);
            u.touch(t * MS, &finger(x, y));
            u.touch((t + 40) * MS, &[]);
            u.frame((t + 60) * MS);
            assert_eq!(u.app().0, at, "{x} {y}");
        }
        // From the third part up into the first.
        let k = u.rect(11).unwrap();
        let (x, y) = (k.x + 20.0, k.y + 50.0);
        u.touch(1000 * MS, &finger(x, y));
        for i in 1..=20 {
            u.touch((1000 + i * 16) * MS, &finger(x, y - line * 2.0 * i as f32 / 20.0));
            u.frame((1000 + i * 16) * MS);
        }
        u.touch(1400 * MS, &[]);
        u.frame(1420 * MS);
        let c = u.rect(9).unwrap();
        assert!(u.app().0 <= PARTS[0].len() && (c.y - 10.0).abs() < 1.0, "{} {c:?}", u.app().0);
    }

    /// Two pages of cards at other places, with other words; and a list that loses a row and gains one.
    struct Turns {
        page: usize,
        apart: bool,
        font: FontRef,
    }

    impl App for Turns {
        type Msg = usize;
        fn update(&mut self, m: usize) {
            self.page = m;
        }
        fn view(&self) -> View<usize> {
            let card = |k: u64, h: f32, words: &str| {
                let v = column(vec![text(words, &self.font, 16.0)]).padding(10.0).height(Size::Fixed(h));
                let v = v.fill([0.2, 0.2, 0.3, 1.0], 12.0, 0.0).key(k);
                if self.apart { v.apart() } else { v }
            };
            column(match self.page {
                0 => vec![card(1, 60.0, "Wake up"), card(2, 60.0, "Work")],
                1 => vec![text("Cities", &self.font, 30.0).key(9), card(11, 100.0, "Tokyo"), card(12, 60.0, "Work")],
                // One row gone and one new: a list that changed.
                _ => vec![card(1, 60.0, "Wake up"), card(3, 60.0, "Gym")],
            })
            .spacing(10.0)
            .padding(20.0)
        }
    }

    fn turns(apart: bool) -> Ui<Turns> {
        let mut u = Ui::new(Turns { page: 0, apart, font: inter() }, [360.0, 640.0], 1.0, Mode::Beautiful);
        u.frame(0);
        u.frame(16 * MS);
        u
    }

    /// The top and height of each card seen, from the top.
    fn cards_of(u: &Ui<Turns>) -> Vec<(f32, f32)> {
        let cards = u.scene.layers().filter(|(_, l)| matches!(l.paint(), Paint::Card { .. }) && l.opacity > 0.0);
        let mut v: Vec<_> = cards.map(|(_, l)| (l.at[1], l.size[1])).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    #[test]
    fn a_list_does_not_cut_what_is_on_its_way_into_it() {
        let (screen, list) = (Rect::new(0.0, 0.0, 720.0, 1560.0), Rect::new(48.0, 200.0, 624.0, 1000.0));
        // A row that will be seen whole: not cut on its way, at the sides or above.
        assert_eq!(on_way(&screen, &list, &Rect::new(48.0, 300.0, 624.0, 100.0)), screen);
        // One that ends half under the list's end is cut there all the way, and not at the sides.
        let c = on_way(&screen, &list, &Rect::new(48.0, 1150.0, 624.0, 100.0));
        assert_eq!((c.x, c.w, c.y, c.h), (0.0, 720.0, 200.0, 1000.0));
    }

    #[test]
    fn a_page_that_leaves_becomes_the_one_that_comes() {
        let mut u = turns(false);
        assert_eq!(cards_of(&u), [(20.0, 60.0), (90.0, 60.0)]);
        let ids: Vec<_> =
            u.scene.layers().filter(|(_, l)| matches!(l.paint(), Paint::Card { .. })).map(|l| l.0).collect();
        u.send(1);
        u.frame(32 * MS);
        // The same two cards, where they were, solid, on their way to the new places; no third one.
        assert_eq!(cards_of(&u), [(20.0, 60.0), (90.0, 60.0)]);
        u.frame(48 * MS);
        u.frame(110 * MS);
        let half = cards_of(&u);
        assert!(half.len() == 2 && half[0].0 > 21.0 && half[0].1 > 61.0 && half[1].0 > 91.0, "{half:?}");
        assert!(ids.iter().all(|i| u.scene.get(*i).is_some_and(|l| l.opacity == 1.0)));
        // Words that stay the same are the same layer; the others show both, one fading into the other.
        let words = |u: &Ui<Turns>, s: &str| {
            let is = |l: &render::Layer| matches!(l.paint(), Paint::Text { text, .. } if text == s);
            u.scene.layers().filter(|(_, l)| is(l)).map(|(_, l)| (l.at[1], l.opacity)).collect::<Vec<_>>()
        };
        assert_eq!((words(&u, "Work").len(), words(&u, "Work")[0].1), (1, 1.0));
        let (old, new) = (words(&u, "Wake up"), words(&u, "Tokyo"));
        assert!(old.len() == 1 && new.len() == 1 && (old[0].0 - new[0].0).abs() < 1.0, "{old:?} {new:?}");
        // What one loses the other gains: there is no moment without words.
        assert!(old[0].1 > 0.0 && new[0].1 > 0.0 && (old[0].1 + new[0].1 - 1.0).abs() < 0.01, "{old:?} {new:?}");
        // Turned round half way: from where they are, and at rest nothing is left over.
        u.send(0);
        u.frame(126 * MS);
        let turned = cards_of(&u);
        assert!(turned.len() == 2 && (turned[0].0 - half[0].0).abs() < 12.0, "{half:?} {turned:?}");
        for i in 0..200 {
            u.frame((142 + i * 16) * MS);
        }
        assert_eq!(cards_of(&u), [(20.0, 60.0), (90.0, 60.0)]);
        assert_eq!(u.scene.layers().count(), 4);
        assert!(!u.frame(4000 * MS), "at rest");
    }

    #[test]
    fn a_row_that_goes_is_not_the_row_that_comes_and_what_is_apart_stays_so() {
        for (apart, page) in [(false, 2), (true, 1)] {
            let mut u = turns(apart);
            let gone = u.scene.layers().filter(|(_, l)| matches!(l.paint(), Paint::Card { .. })).last().unwrap().0;
            u.send(page);
            for i in 2..200 {
                u.frame(i * 16 * MS);
            }
            assert!(u.scene.get(gone).is_none(), "it went");
        }
    }
}
