//! Describe the screen, the system adds the rest (D110 (4), D125). An app is a state, [`App::view`] that says what
//! the screen is for it, and [`App::update`] that changes it for a message. After each message the kit compares the
//! new view with the last one and sends the system only what differs; the system moves, fades and restyles.
//!
//! ```no_run
//! use lumenapp::kit::*;
//!
//! struct Counter(u32);
//!
//! impl App for Counter {
//!     type Msg = ();
//!     fn view(&self, _room: (f32, f32)) -> View<()> {
//!         column(vec![text(format!("Tapped {} times", self.0)), main_button("Add", ())]).spacing(14.0).padding(24.0)
//!     }
//!     fn update(&mut self, _: (), _: &mut Sys) -> std::io::Result<()> {
//!         self.0 += 1;
//!         Ok(())
//!     }
//! }
//!
//! lumenapp::kit::run("counter", Counter(0))?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! What a view is the same as from one view to the next: the one with the same [`View::key`] under the same parent,
//! else the one at the same place among those without a key. Give a key to what comes, goes or changes places.

use crate::{Align, Elevation, Event, Frame, Layout, Motion, Node, ROOT, Radius, Role, TextRole};
use lumenc::RAW;
use std::collections::HashMap;
use std::io;

/// An app: its state is `self`.
pub trait App {
    /// What a tap can mean.
    type Msg: Clone;
    /// The whole screen for the state now, in a room of this width and height (units).
    fn view(&self, room: (f32, f32)) -> View<Self::Msg>;
    fn update(&mut self, m: Self::Msg, sys: &mut Sys) -> io::Result<()>;
    /// Everything else the system says: out of sight (save now), a picked file, a surface's next frame.
    fn event(&mut self, _e: Event, _sys: &mut Sys) -> io::Result<()> {
        Ok(())
    }
}

/// The system, for what is not on the screen: home card, files, own pixels.
pub struct Sys<'a> {
    /// The connection itself, for anything the kit has no name for (D88). The tree under [`ROOT`]'s first child is
    /// the kit's: nodes of your own go under a node of yours.
    pub app: &'a mut crate::App,
    keys: &'a HashMap<u64, Node>,
}

impl Sys<'_> {
    /// The node of the view with this key, as it is on the screen now.
    pub fn node(&self, key: u64) -> Option<Node> {
        self.keys.get(&key).copied()
    }
    /// See [`crate::App::frame`]: a buffer for the [`surface`] with this key.
    pub fn frame(&mut self, key: u64) -> Option<Frame<'_>> {
        self.app.frame(self.node(key)?)
    }
    /// Shows what was drawn into [`Sys::frame`].
    pub fn present(&mut self, key: u64) -> io::Result<()> {
        self.node(key).map_or(Ok(()), |n| self.app.present(n))
    }
    pub fn card(&mut self, c: Option<&crate::Card>) -> io::Result<()> {
        self.app.card(c)
    }
    pub fn ask_file(&mut self, ask: u32, why: &str) -> io::Result<()> {
        self.app.ask_file(ask, why)
    }
}

/// A colour: a role of the user's style, or a raw `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    Role(Role),
    Raw(u32),
}
impl From<Role> for Color {
    fn from(r: Role) -> Color {
        Color::Role(r)
    }
}
impl From<u32> for Color {
    fn from(c: u32) -> Color {
        Color::Raw(c)
    }
}

/// How round a card's corners are: a token, or units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Round {
    Token(Radius),
    Units(f32),
}
impl From<Radius> for Round {
    fn from(r: Radius) -> Round {
        Round::Token(r)
    }
}
impl From<f32> for Round {
    fn from(r: f32) -> Round {
        Round::Units(r)
    }
}

/// How wide or high a view is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Size {
    /// As its contents need.
    #[default]
    Auto,
    /// Units.
    Fixed(f32),
    /// A share of the room left.
    Grow(f32),
}

/// Where children sit across the direction they are stacked in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cross {
    Start = 0,
    Center = 1,
    End = 2,
    Stretch = 3,
}

/// Where children sit along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Main {
    Start = 0,
    Center = 1,
    End = 2,
    Between = 3,
}

#[derive(Clone, Debug, PartialEq)]
struct Label {
    text: String,
    size: f32,
    style: Option<TextRole>,
    color: Color,
    align: Align,
    bold: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Fill {
    color: Color,
    round: Round,
    elevation: Elevation,
}

/// What a node is, apart from its children and its message.
#[derive(Clone, Debug, PartialEq)]
struct Props {
    layout: Layout,
    label: Option<Label>,
    fill: Option<Fill>,
    look: (f32, f32, Option<Motion>),
    state: (bool, bool),
    surface: Option<(u32, u32)>,
    morph: u64,
}

/// A piece of the screen.
#[derive(Clone, Debug)]
pub struct View<M> {
    key: Option<u64>,
    props: Props,
    tap: Option<M>,
    children: Vec<View<M>>,
}

fn stacked<M>(axis: u8, children: Vec<View<M>>) -> View<M> {
    let props = Props {
        layout: Layout { axis, ..Default::default() },
        label: None,
        fill: None,
        look: (1.0, 1.0, None),
        state: (false, false),
        surface: None,
        morph: 0,
    };
    View { key: None, props, tap: None, children }
}

/// Children one under the other, as wide as the column.
pub fn column<M>(children: Vec<View<M>>) -> View<M> {
    stacked(0, children).cross(Cross::Stretch)
}
/// Children side by side.
pub fn row<M>(children: Vec<View<M>>) -> View<M> {
    stacked(1, children)
}
/// Children on top of each other, the last in front.
pub fn stack<M>(children: Vec<View<M>>) -> View<M> {
    stacked(2, children)
}
/// Takes the room that is left.
pub fn spacer<M>() -> View<M> {
    stacked(0, vec![]).grow(1.0)
}
/// Words in the system's body style; [`View::style`], [`View::text_size`], [`View::color`] and [`View::align`]
/// change how they look.
pub fn text<M>(s: impl Into<String>) -> View<M> {
    let mut v = stacked(0, vec![]);
    let (style, color) = (Some(TextRole::Body), Color::Role(Role::OnSurface));
    v.props.label = Some(Label { text: s.into(), size: 0.0, style, color, align: Align::Start, bold: false });
    v
}
/// Pixels the app draws itself (D65), `width` x `height` of them: give it a key, and draw at
/// [`Event::Surface`] and [`Event::Frame`] through [`Sys::frame`].
pub fn surface<M>(key: u64, width: u32, height: u32) -> View<M> {
    let mut v = stacked(0, vec![]).key(key);
    v.props.surface = Some((width, height));
    v
}

/// A button: a quiet pane with words on it, 56 units high.
pub fn button<M>(words: impl Into<String>, m: M) -> View<M> {
    let words = text(words).style(TextRole::Subheading).align(Align::Center);
    let b = column(vec![words]).cross(Cross::Center).main(Main::Center).height(Size::Fixed(56.0));
    b.fill(Role::Surface, Radius::L).lift(Elevation::Low).on_tap(m)
}
/// The main button of a screen, in the user's accent.
pub fn main_button<M>(words: impl Into<String>, m: M) -> View<M> {
    let words = text(words).style(TextRole::Subheading).align(Align::Center).color(Role::OnAccent);
    let b = column(vec![words]).cross(Cross::Center).main(Main::Center).height(Size::Fixed(56.0));
    b.fill(Role::Accent, Radius::Full).on_tap(m)
}

/// How high a [`bar`] is, in units.
pub const BAR: f32 = 64.0;

/// A glass bar: its parts side by side, 64 units high. What scrolls behind it shows through, blurred, and its tint
/// keeps the words on it readable over anything (they take one colour, whatever they ask for; a filled button on it
/// keeps its own). A finger on it does not reach what is behind. Give it to [`under_bars`].
pub fn bar<M>(parts: Vec<View<M>>) -> View<M> {
    let b = row(parts).cross(Cross::Center).height(Size::Fixed(BAR)).spacing(10.0);
    b.padding_each(20.0, 8.0, 8.0, 8.0).fill(Role::Bar, Radius::Full)
}

/// A page whose content scrolls under its bars: a glass bar at the top, one at the foot, or both. At either end of
/// the content the bar there covers nothing. A bar of the app's own may have any fixed height.
pub fn under_bars<M>(top: Option<View<M>>, content: Vec<View<M>>, bottom: Option<View<M>>) -> View<M> {
    let room = |b: &Option<View<M>>| match b.as_ref().map(|b| b.props.layout) {
        Some(l) if l.height_kind == 1 => l.height + 12.0,
        Some(_) => BAR + 12.0,
        None => 0.0,
    };
    let page = column(content).spacing(14.0).padding_each(0.0, room(&top), 0.0, room(&bottom)).scroll().grow(1.0);
    // (The room between the bars is nobody's: a finger there is on the content.)
    let bars = [top, Some(spacer()), bottom].into_iter().flatten().collect();
    stack(vec![page, column(bars).grow(1.0)]).cross(Cross::Stretch).grow(1.0)
}

/// Pages opened one out of the other, the last in sight: `pages(vec![list])`, then `pages(vec![list, page])`. Those
/// under it stay as they are (a list where it was scrolled to), unseen and out of a finger's reach. Give the row and
/// the page it opens the same [`View::morph`]: the page opens out of the row and closes into it.
pub fn pages<M>(open: Vec<View<M>>) -> View<M> {
    let last = open.len().saturating_sub(1);
    let seen = |(i, p): (usize, View<M>)| if i < last { p.opacity(0.0) } else { p };
    stack(open.into_iter().enumerate().map(seen).collect()).cross(Cross::Stretch).grow(1.0)
}

impl<M> View<M> {
    /// The thing it stands for (D122), any number of the app's but 0. Of two views with the same one, the bigger opens
    /// out of the smaller when it comes, and closes into it when it goes. The page needs a card ([`View::fill`]) to
    /// be a box that opens; without one, what it holds just moves and is cut off. See [`pages`].
    pub fn morph(mut self, thing: u64) -> Self {
        self.props.morph = thing;
        self
    }
    /// Who this is among its siblings, so that it is moved and changed instead of made anew. Unique in the app for
    /// what [`Sys::node`] looks up.
    pub fn key(mut self, k: u64) -> Self {
        self.key = Some(k);
        self
    }
    pub fn cross(mut self, c: Cross) -> Self {
        self.props.layout.cross = c as u8;
        self
    }
    pub fn main(mut self, m: Main) -> Self {
        self.props.layout.main = m as u8;
        self
    }
    pub fn width(mut self, s: Size) -> Self {
        (self.props.layout.width_kind, self.props.layout.width) = coded(s);
        self
    }
    pub fn height(mut self, s: Size) -> Self {
        (self.props.layout.height_kind, self.props.layout.height) = coded(s);
        self
    }
    /// Fixed width and height.
    pub fn size(self, w: f32, h: f32) -> Self {
        self.width(Size::Fixed(w)).height(Size::Fixed(h))
    }
    /// A share of the room left, both ways.
    pub fn grow(self, share: f32) -> Self {
        self.width(Size::Grow(share)).height(Size::Grow(share))
    }
    pub fn padding(self, p: f32) -> Self {
        self.padding_each(p, p, p, p)
    }
    pub fn padding_each(mut self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        self.props.layout.padding = [left, top, right, bottom];
        self
    }
    /// Room between children.
    pub fn spacing(mut self, s: f32) -> Self {
        self.props.layout.spacing = s;
        self
    }
    /// Longer than its room: a finger scrolls it.
    pub fn scroll(mut self) -> Self {
        self.props.layout.scroll = 1;
        self
    }
    /// A card behind the children.
    pub fn fill(mut self, color: impl Into<Color>, round: impl Into<Round>) -> Self {
        let elevation = self.props.fill.map_or(Elevation::None, |f| f.elevation);
        self.props.fill = Some(Fill { color: color.into(), round: round.into(), elevation });
        self
    }
    /// How far the card stands off the page (its shadow); after [`View::fill`].
    pub fn lift(mut self, e: Elevation) -> Self {
        if let Some(f) = &mut self.props.fill {
            f.elevation = e;
        }
        self
    }
    pub fn opacity(mut self, o: f32) -> Self {
        self.props.look.0 = o;
        self
    }
    pub fn scale(mut self, s: f32) -> Self {
        self.props.look.1 = s;
        self
    }
    /// How changes of this view and its children move.
    pub fn spring(mut self, m: Motion) -> Self {
        self.props.look.2 = Some(m);
        self
    }
    /// Dimmed, and no tap reaches it or its children.
    pub fn disabled(mut self, yes: bool) -> Self {
        self.props.state.0 = yes;
        self
    }
    /// The one in use among several: its card takes the accent.
    pub fn selected(mut self, yes: bool) -> Self {
        self.props.state.1 = yes;
        self
    }
    pub fn on_tap(mut self, m: M) -> Self {
        self.tap = Some(m);
        self
    }

    fn words(mut self, f: impl FnOnce(&mut Label)) -> Self {
        if let Some(l) = &mut self.props.label {
            f(l);
        }
        self
    }
    /// The words' text style (it follows the user's text size).
    pub fn style(self, t: TextRole) -> Self {
        self.words(|l| l.style = Some(t))
    }
    /// The words at a size of the app's own, in units, in place of a style.
    pub fn text_size(self, units: f32) -> Self {
        self.words(|l| (l.style, l.size) = (None, units))
    }
    /// Semibold words, with [`View::text_size`] (a style has a weight of its own).
    pub fn bold(self) -> Self {
        self.words(|l| l.bold = true)
    }
    pub fn color(self, c: impl Into<Color>) -> Self {
        self.words(|l| l.color = c.into())
    }
    /// Where lines sit across the view's width.
    pub fn align(self, a: Align) -> Self {
        self.words(|l| l.align = a)
    }
}

fn coded(s: Size) -> (u8, f32) {
    match s {
        Size::Auto => (0, 0.0),
        Size::Fixed(x) => (1, x),
        Size::Grow(x) => (2, x),
    }
}

/// What the comparison sends its edits to: the connection, or a tree in a test.
trait Wire {
    fn add(&mut self, parent: Node, index: u32) -> io::Result<Node>;
    fn remove(&mut self, n: Node) -> io::Result<()>;
    /// To place `index` among its siblings, counted without it.
    fn place(&mut self, n: Node, index: u32) -> io::Result<()>;
    fn layout(&mut self, n: Node, l: Layout) -> io::Result<()>;
    fn label(&mut self, n: Node, l: &Label) -> io::Result<()>;
    fn fill(&mut self, n: Node, f: &Fill) -> io::Result<()>;
    fn look(&mut self, n: Node, l: (f32, f32, Option<Motion>)) -> io::Result<()>;
    fn state(&mut self, n: Node, disabled: bool, selected: bool) -> io::Result<()>;
    fn tap(&mut self, n: Node, tag: u32) -> io::Result<()>;
    fn surface(&mut self, n: Node, width: u32, height: u32) -> io::Result<()>;
    fn morph(&mut self, n: Node, thing: u64) -> io::Result<()>;
}

impl Wire for crate::App {
    fn add(&mut self, parent: Node, index: u32) -> io::Result<Node> {
        self.node_at(parent, index)
    }
    fn remove(&mut self, n: Node) -> io::Result<()> {
        crate::App::remove(self, n)
    }
    fn place(&mut self, n: Node, index: u32) -> io::Result<()> {
        self.move_to(n, index)
    }
    fn layout(&mut self, n: Node, l: Layout) -> io::Result<()> {
        crate::App::layout(self, n, l)
    }
    fn label(&mut self, n: Node, l: &Label) -> io::Result<()> {
        if let (Some(style), Color::Role(role)) = (l.style, l.color) {
            return self.label_style(n, &l.text, style, role, l.align);
        }
        let (raw, role) = match l.color {
            Color::Role(r) => (crate::WHITE, r as u8),
            Color::Raw(c) => (c, RAW),
        };
        self.label_mixed(n, &l.text, l.size, raw, l.align, l.bold, l.style.map_or(RAW, |t| t as u8), role)
    }
    fn fill(&mut self, n: Node, f: &Fill) -> io::Result<()> {
        match (f.color, f.round) {
            (Color::Role(c), Round::Token(r)) => self.fill_style(n, c, r, f.elevation),
            _ => {
                let (raw, role) = match f.color {
                    Color::Role(r) => (0, r as u8),
                    Color::Raw(c) => (c, RAW),
                };
                let (units, round) = match f.round {
                    Round::Token(r) => (0.0, r as u8),
                    Round::Units(u) => (u, RAW),
                };
                self.fill_mixed(n, raw, units, 0.0, role, round, f.elevation as u8)
            }
        }
    }
    fn look(&mut self, n: Node, (opacity, scale, spring): (f32, f32, Option<Motion>)) -> io::Result<()> {
        match spring {
            Some(m) => self.look_spring(n, opacity, scale, m),
            None => crate::App::look(self, n, opacity, scale),
        }
    }
    fn state(&mut self, n: Node, disabled: bool, selected: bool) -> io::Result<()> {
        crate::App::state(self, n, disabled, selected)
    }
    fn tap(&mut self, n: Node, tag: u32) -> io::Result<()> {
        self.on_tap(n, tag)
    }
    fn surface(&mut self, n: Node, width: u32, height: u32) -> io::Result<()> {
        crate::App::surface(self, n, width, height)
    }
    fn morph(&mut self, n: Node, thing: u64) -> io::Result<()> {
        crate::App::morph(self, n, thing)
    }
}

/// A node as the system has it.
struct Kept {
    node: Node,
    key: Option<u64>,
    props: Props,
    tapped: bool,
    children: Vec<Kept>,
}

impl Kept {
    /// Whether this node can become `v`: words, a card and own pixels can change on a node, not be taken off it.
    fn fits<M>(&self, v: &View<M>) -> bool {
        let p = &v.props;
        self.key == v.key
            && self.props.label.is_some() == p.label.is_some()
            && (self.props.fill.is_none() || p.fill.is_some())
            && self.props.surface.is_some() == p.surface.is_some()
    }
}

/// The screen as last sent, and what each node's tap means.
struct Screen<M> {
    top: Vec<Kept>,
    taps: HashMap<u32, M>,
    keys: HashMap<u64, Node>,
    /// Edits of this turn.
    sent: usize,
}

impl<M> Default for Screen<M> {
    fn default() -> Self {
        Screen { top: vec![], taps: HashMap::new(), keys: HashMap::new(), sent: 0 }
    }
}

impl<M: Clone> Screen<M> {
    /// Makes the system's tree show `v`: how many edits that took.
    fn show(&mut self, w: &mut impl Wire, v: View<M>) -> io::Result<usize> {
        self.taps.clear();
        self.keys.clear();
        self.sent = 0;
        let top = std::mem::take(&mut self.top);
        self.top = self.children(w, ROOT, top, vec![v])?;
        Ok(self.sent)
    }

    fn children(&mut self, w: &mut impl Wire, at: Node, old: Vec<Kept>, new: Vec<View<M>>) -> io::Result<Vec<Kept>> {
        // Who stays: by key, or by place among those without one.
        let mut keyed: HashMap<u64, usize> = HashMap::new();
        let mut plain = vec![];
        for (i, k) in old.iter().enumerate() {
            match k.key {
                Some(key) => drop(keyed.insert(key, i)),
                None => plain.push(i),
            }
        }
        let mut plain = plain.into_iter();
        let mut old: Vec<Option<Kept>> = old.into_iter().map(Some).collect();
        let mut pairs = vec![];
        for v in new {
            let i = match v.key {
                Some(key) => keyed.remove(&key),
                None => plain.next(),
            };
            let kept = i.and_then(|i| old.get_mut(i)?.take_if(|k| k.fits(&v)).map(|k| (i, k)));
            pairs.push((v, kept));
        }
        for k in old.into_iter().flatten() {
            w.remove(k.node)?;
            self.sent += 1;
        }
        // The order the system has them in now (by their old places), edited along.
        let mut order: Vec<usize> = pairs.iter().filter_map(|p| p.1.as_ref().map(|k| k.0)).collect();
        order.sort_unstable();
        let mut done = vec![];
        for (n, (v, kept)) in pairs.into_iter().enumerate() {
            // Before place `n` everything is as it should be: `order` holds what is left of the old ones.
            let kept = match kept {
                Some((i, k)) => {
                    if order.first() == Some(&i) {
                        order.remove(0);
                    } else {
                        order.retain(|o| *o != i);
                        w.place(k.node, n as u32)?;
                        self.sent += 1;
                    }
                    Some(k)
                }
                None => None,
            };
            done.push(self.one(w, at, n as u32, kept, v)?);
        }
        Ok(done)
    }

    fn one(&mut self, w: &mut impl Wire, at: Node, n: u32, old: Option<Kept>, v: View<M>) -> io::Result<Kept> {
        let View { key, props, tap, children } = v;
        let (node, was, tapped, under) = match old {
            Some(k) => (k.node, Some(k.props), k.tapped, k.children),
            None => {
                self.sent += 1;
                (w.add(at, n)?, None, false, vec![])
            }
        };
        // A new node is a column with nothing on it.
        let bare = stacked::<M>(0, vec![]).props;
        let was = was.unwrap_or(bare);
        if props.layout != was.layout {
            w.layout(node, props.layout)?;
            self.sent += 1;
        }
        if let Some(l) = props.label.as_ref().filter(|_| props.label != was.label) {
            w.label(node, l)?;
            self.sent += 1;
        }
        if let Some(f) = props.fill.as_ref().filter(|_| props.fill != was.fill) {
            w.fill(node, f)?;
            self.sent += 1;
        }
        if props.look != was.look {
            w.look(node, props.look)?;
            self.sent += 1;
        }
        if props.morph != was.morph {
            w.morph(node, props.morph)?;
            self.sent += 1;
        }
        if props.state != was.state {
            w.state(node, props.state.0, props.state.1)?;
            self.sent += 1;
        }
        if let Some((x, y)) = props.surface.filter(|_| props.surface != was.surface) {
            w.surface(node, x, y)?;
            self.sent += 1;
        }
        // A tap says which node; what that means is looked up here, so a changed meaning costs no edit.
        if tap.is_some() != tapped {
            w.tap(node, if tap.is_some() { node.0 } else { 0 })?;
            self.sent += 1;
        }
        let tapped = tap.is_some();
        if let Some(m) = tap {
            self.taps.insert(node.0, m);
        }
        if let Some(k) = key {
            self.keys.insert(k, node);
        }
        let children = self.children(w, node, under, children)?;
        Ok(Kept { node, key, props, tapped, children })
    }
}

/// Runs the app until its window is closed.
pub fn run<A: App>(name: &str, mut a: A) -> io::Result<()> {
    let mut app = crate::App::connect(name)?;
    let mut screen = Screen::default();
    loop {
        let v = a.view(app.size());
        if screen.show(&mut app, v)? > 0 {
            app.commit()?;
        }
        let e = app.wait()?;
        let mut sys = Sys { app: &mut app, keys: &screen.keys };
        match e {
            Event::Close => return Ok(()),
            // A tap on something that went meanwhile means nothing.
            Event::Tapped(n) => {
                if let Some(m) = screen.taps.get(&n).cloned() {
                    a.update(m, &mut sys)?;
                }
            }
            e => a.event(e, &mut sys)?,
        }
    }
}

/// [`run`] for an app's `main`: says what went wrong and ends.
pub fn main<A: App>(name: &str, a: A) {
    if let Err(e) = run(name, a) {
        eprintln!("{name}: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system's side: the tree the edits make.
    #[derive(Default)]
    struct Tree {
        nodes: HashMap<u32, (Props, u32, Vec<u32>)>,
        next: u32,
        log: Vec<String>,
    }

    impl Tree {
        fn new() -> Tree {
            let mut t = Tree { next: 1, ..Default::default() };
            t.nodes.insert(0, (stacked::<u8>(0, vec![]).props, 0, vec![]));
            t
        }
        fn at(&mut self, n: Node, what: &str) -> &mut (Props, u32, Vec<u32>) {
            self.log.push(format!("{what} {}", n.0));
            self.nodes.get_mut(&n.0).expect("a node that is there")
        }
        fn parent(&mut self, n: Node) -> &mut Vec<u32> {
            let p = self.nodes.iter().find(|(_, x)| x.2.contains(&n.0)).map(|(id, _)| *id).expect("a parent");
            &mut self.nodes.get_mut(&p).unwrap().2
        }
        /// What is drawn: props, tag set or not, children.
        fn drawn(&self, id: u32) -> String {
            let (p, tag, kids) = &self.nodes[&id];
            assert!(*tag == 0 || *tag == id);
            format!("({p:?} {} {:?})", *tag != 0, kids.iter().map(|k| self.drawn(*k)).collect::<Vec<_>>())
        }
    }

    impl Wire for Tree {
        fn add(&mut self, parent: Node, index: u32) -> io::Result<Node> {
            let id = self.next;
            self.next += 1;
            self.at(parent, "add under").2.insert(index as usize, id);
            self.nodes.insert(id, (stacked::<u8>(0, vec![]).props, 0, vec![]));
            Ok(Node(id))
        }
        fn remove(&mut self, n: Node) -> io::Result<()> {
            self.at(n, "remove");
            self.parent(n).retain(|k| *k != n.0);
            let mut gone = vec![n.0];
            while let Some(id) = gone.pop() {
                gone.extend(self.nodes.remove(&id).unwrap().2);
            }
            Ok(())
        }
        fn place(&mut self, n: Node, index: u32) -> io::Result<()> {
            self.at(n, "place");
            let p = self.parent(n);
            p.retain(|k| *k != n.0);
            p.insert(index as usize, n.0);
            Ok(())
        }
        fn layout(&mut self, n: Node, l: Layout) -> io::Result<()> {
            self.at(n, "layout").0.layout = l;
            Ok(())
        }
        fn label(&mut self, n: Node, l: &Label) -> io::Result<()> {
            self.at(n, "label").0.label = Some(l.clone());
            Ok(())
        }
        fn fill(&mut self, n: Node, f: &Fill) -> io::Result<()> {
            self.at(n, "fill").0.fill = Some(*f);
            Ok(())
        }
        fn look(&mut self, n: Node, l: (f32, f32, Option<Motion>)) -> io::Result<()> {
            self.at(n, "look").0.look = l;
            Ok(())
        }
        fn state(&mut self, n: Node, disabled: bool, selected: bool) -> io::Result<()> {
            self.at(n, "state").0.state = (disabled, selected);
            Ok(())
        }
        fn tap(&mut self, n: Node, tag: u32) -> io::Result<()> {
            self.at(n, "tap").1 = tag;
            Ok(())
        }
        fn surface(&mut self, n: Node, width: u32, height: u32) -> io::Result<()> {
            self.at(n, "surface").0.surface = Some((width, height));
            Ok(())
        }
        fn morph(&mut self, n: Node, thing: u64) -> io::Result<()> {
            self.at(n, "morph").0.morph = thing;
            Ok(())
        }
    }

    /// Shows `v` and returns the edits it took.
    fn edits(s: &mut Screen<u8>, t: &mut Tree, v: View<u8>) -> Vec<String> {
        t.log.clear();
        let n = s.show(t, v).unwrap();
        assert_eq!(n, t.log.len());
        t.log.clone()
    }

    #[test]
    fn only_what_changed_is_sent() {
        let (mut s, mut t) = (Screen::default(), Tree::new());
        let v = |n: u32, m: u8| column(vec![text(format!("{n}")), main_button("Add", m)]).padding(24.0);
        assert!(edits(&mut s, &mut t, v(0, 1)).len() > 5);
        assert!(edits(&mut s, &mut t, v(0, 1)).is_empty());
        assert_eq!(edits(&mut s, &mut t, v(1, 1)), ["label 2"]);
        // Another meaning of the same button: no edit, the new message.
        assert!(edits(&mut s, &mut t, v(1, 7)).is_empty());
        assert_eq!(s.taps.values().copied().collect::<Vec<_>>(), [7]);
    }

    #[test]
    fn a_page_opens_over_a_list_that_stays() {
        let (mut s, mut t) = (Screen::default(), Tree::new());
        let list = || column(vec![text("row").morph(7)]);
        edits(&mut s, &mut t, pages(vec![list()]));
        let page = || column(vec![text("page")]).fill(Role::Surface, Radius::Xl).morph(7);
        // The list (node 2) is only hidden; the page is new, the same thing as the row.
        let open = edits(&mut s, &mut t, pages(vec![list(), page()]));
        assert_eq!(open[0], "look 2");
        assert!(open.contains(&"morph 4".to_string()) && !open.iter().any(|e| e.starts_with("remove")), "{open:?}");
        assert_eq!(edits(&mut s, &mut t, pages(vec![list()])), ["remove 4", "look 2"]);
    }

    #[test]
    fn a_page_leaves_room_for_the_bars_it_has() {
        let pads = |top: bool, foot: Option<f32>| {
            let foot = foot.map(|h| bar::<u8>(vec![]).height(Size::Fixed(h)));
            let v = under_bars(top.then(|| bar(vec![])), vec![text("words")], foot);
            let p = v.children[0].props.layout;
            assert_eq!(p.scroll, 1);
            (p.padding[1], p.padding[3], v.children[1].children.len())
        };
        assert_eq!(pads(true, None), (BAR + 12.0, 0.0, 2));
        assert_eq!(pads(true, Some(80.0)), (BAR + 12.0, 92.0, 3));
        assert_eq!(pads(false, None), (0.0, 0.0, 1));
    }

    #[test]
    fn a_keyed_view_moves_and_one_that_comes_or_goes_leaves_the_others_alone() {
        let (mut s, mut t) = (Screen::default(), Tree::new());
        let list = |k: &[u64]| column(k.iter().map(|k| text(format!("row {k}")).key(*k)).collect::<Vec<View<u8>>>());
        edits(&mut s, &mut t, list(&[1, 2, 3, 4]));
        let node = |s: &Screen<u8>, k: u64| s.keys[&k];
        let (one, four) = (node(&s, 1), node(&s, 4));
        assert_eq!(edits(&mut s, &mut t, list(&[4, 1, 2, 3])), [format!("place {}", four.0)]);
        assert_eq!(edits(&mut s, &mut t, list(&[4, 2, 3])), [format!("remove {}", one.0)]);
        assert_eq!(edits(&mut s, &mut t, list(&[4, 9, 2, 3])).len(), 2, "a node and its words");
        assert_eq!(node(&s, 4), four);
    }

    /// Whatever the two views are: the edits from one to the other give the tree the second makes from nothing.
    #[test]
    fn edits_lead_to_the_same_screen_as_building_it_anew() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut roll = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) % n
        };
        fn some(roll: &mut impl FnMut(u64) -> u64, depth: u32) -> View<u8> {
            let kids = if depth == 0 { 0 } else { roll(5) };
            let mut kids: Vec<View<u8>> = (0..kids).map(|_| some(roll, depth - 1)).collect();
            let mut v = match roll(4) {
                0 => text(format!("{}", roll(3))),
                1 => row(std::mem::take(&mut kids)),
                2 => surface(roll(4), 4, 4 + roll(2) as u32),
                _ => column(std::mem::take(&mut kids)),
            };
            if roll(2) == 0 {
                // Now and then two of the same key: an app's mistake, still no wrong screen.
                v = v.key(roll(6));
            }
            if roll(3) == 0 {
                v = v.fill(roll(2) as u32, 3.0);
            }
            if roll(3) == 0 {
                v = v.on_tap(roll(9) as u8);
            }
            v.disabled(roll(4) == 0).opacity(roll(2) as f32).spacing(roll(2) as f32)
        }
        let (mut s, mut t) = (Screen::default(), Tree::new());
        for _ in 0..3000 {
            let v = some(&mut roll, 3);
            edits(&mut s, &mut t, v.clone());
            let (mut s2, mut t2) = (Screen::default(), Tree::new());
            edits(&mut s2, &mut t2, v);
            assert_eq!(t.drawn(0), t2.drawn(0));
            assert_eq!(s.taps.len(), s2.taps.len());
            assert_eq!(t.nodes.len(), t2.nodes.len(), "nothing left behind");
        }
    }
}
