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

use crate::{Align, Elevation, Enter, Event, Field, Fold, Frame, Layout, Motion, Node, ROOT, Radius, Role, TextRole};
use lumenc::RAW;
use std::collections::HashMap;
use std::io;
use std::rc::Rc;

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
    /// What the app wants to find again when it starts anew, in bytes of its own making; none: nothing. The kit keeps
    /// it (up to 256 KiB, in the app's own folder, as `state`) each time the app goes out of sight, and when a new
    /// build takes its place while it is open (D125).
    fn save(&self) -> Option<Vec<u8>> {
        None
    }
    /// Takes up what an earlier run saved, before the first view. That run may have been an older build, and a file can
    /// be broken: what does not read is left out.
    fn restore(&mut self, _saved: &[u8]) {}
    /// Once, before the first screen and after [`App::restore`].
    fn start(&mut self, _sys: &mut Sys) -> io::Result<()> {
        Ok(())
    }
}

/// The file [`App::save`] is kept in, and the most it holds.
const STATE: &str = "state";
const STATE_MAX: usize = 256 * 1024;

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
    /// [`crate::App::alarm`].
    pub fn alarm(&mut self, id: u32, title: &str, when: Option<crate::When>) -> io::Result<()> {
        self.app.alarm(id, title, when)
    }
    /// [`crate::App::remind`].
    pub fn remind(&mut self, id: u32, title: &str, when: Option<crate::When>) -> io::Result<()> {
        self.app.remind(id, title, when)
    }
    /// [`crate::App::zone`].
    pub fn zone(&self) -> i32 {
        self.app.zone()
    }
    /// [`crate::App::tick`].
    pub fn tick(&mut self, ms: u32) -> io::Result<()> {
        self.app.tick(ms)
    }
    /// [`crate::App::keys`]: the keyboard for an app that draws its own text.
    pub fn keys(&mut self, enter: Option<crate::Enter>) -> io::Result<()> {
        self.app.keys(enter)
    }
    pub fn ask_file(&mut self, ask: u32, why: &str) -> io::Result<()> {
        self.app.ask_file(ask, why)
    }
    /// [`crate::App::ask_secret`]: the owner's PIN, for this app's secrets.
    pub fn ask_secret(&mut self, ask: u32, why: &str) -> io::Result<()> {
        self.app.ask_secret(ask, why)
    }
    /// [`crate::App::seal`].
    pub fn seal(&mut self, name: &str, plain: &[u8]) -> Option<Vec<u8>> {
        self.app.seal(name, plain)
    }
    /// [`crate::App::open`].
    pub fn open(&mut self, name: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        self.app.open(name, sealed)
    }
    /// [`crate::App::forget`].
    pub fn forget(&mut self) {
        self.app.forget();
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
    near: u64,
    fold: Option<Fold>,
    title: bool,
    apart: bool,
    field: Option<Field>,
}

/// What the owner did in a text field.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    /// The whole text now.
    pub text: String,
    /// Enter was tapped (never in a field of many lines).
    pub enter: bool,
}

/// What a field's typing means to the app.
struct Heard<M>(Rc<dyn Fn(Typed) -> M>);

impl<M> Clone for Heard<M> {
    fn clone(&self) -> Self {
        Heard(self.0.clone())
    }
}

impl<M> std::fmt::Debug for Heard<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Heard")
    }
}

/// A piece of the screen.
#[derive(Clone, Debug)]
pub struct View<M> {
    key: Option<u64>,
    props: Props,
    tap: Option<M>,
    held: Option<M>,
    pulled: Option<M>,
    typed: Option<Heard<M>>,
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
        near: 0,
        fold: None,
        title: false,
        apart: false,
        field: None,
    };
    View { key: None, props, tap: None, held: None, pulled: None, typed: None, children }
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
    // What scrolls ends behind the middle of the top bar: at its top, rows would show beside its round corners.
    let behind = if top.is_some() { (room(&top) - 12.0) * 0.5 } else { 0.0 };
    let page = column(content).spacing(14.0).padding_each(0.0, room(&top) - behind, 0.0, room(&bottom));
    let page = column(vec![page.scroll().grow(1.0)]).padding_each(0.0, behind, 0.0, 0.0).grow(1.0);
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

/// `page` with a sheet over it, or none: the page goes dark behind it, and a finger beside the sheet or one that pulls it
/// down sends `close`. Give the button that opens it and the sheet the same [`View::morph`]: the sheet opens out of the
/// button and closes into it. What it is made of: [`card_over`], and the page under a `Scrim`.
pub fn sheet<M: Clone>(page: View<M>, open: Option<View<M>>, close: M) -> View<M> {
    let mut all = vec![page.key(0)];
    if let Some(s) = open {
        all.push(veil(close.clone()));
        all.push(column(vec![spacer(), s.on_pull(close)]).grow(1.0).key(2));
    }
    stack(all).cross(Cross::Stretch).grow(1.0)
}

/// The card of a [`sheet`]: glass its words read on over anything, with the handle that says it can be pulled down.
pub fn card_over<M>(parts: Vec<View<M>>) -> View<M> {
    let handle = column(vec![]).size(36.0, 4.0).fill(Role::OnSurfaceFaint, Radius::Full);
    let mut all = vec![column(vec![handle]).cross(Cross::Center)];
    all.extend(parts);
    column(all).spacing(14.0).padding_each(18.0, 10.0, 18.0, 18.0).fill(Role::Bar, Radius::Xl)
}

/// The dark over everything behind a sheet or a menu; a tap on it sends `close`.
fn veil<M>(close: M) -> View<M> {
    column(vec![]).grow(1.0).fill(Role::Scrim, Round::Units(0.0)).on_tap(close).key(1)
}

/// What a [`menu`] is about.
pub struct About<M> {
    /// The thing's [`View::morph`].
    pub thing: u64,
    /// How it looks lifted off the page: the same row again, without its taps.
    pub lifted: View<M>,
    /// What can be done with it: the words, and what a tap on them means.
    pub acts: Vec<(String, M)>,
}

/// `page` with a menu about one thing on it, or none. The row stands out of the darkened page
/// where it is, the menu under it (higher up if there is no room). A tap beside it sends `close`. Open it with
/// [`View::on_long`].
pub fn menu<M: Clone>(page: View<M>, about: Option<About<M>>, close: M) -> View<M> {
    let mut all = vec![page.key(0)];
    if let Some(About { thing, lifted, acts }) = about {
        all.push(veil(close));
        let act = |(words, m): (String, M)| {
            let words = text(words).style(TextRole::Subheading);
            let line = column(vec![words]).main(Main::Center).padding_each(16.0, 0.0, 16.0, 0.0);
            line.height(Size::Fixed(50.0)).fill(Role::Veil, Radius::M).on_tap(m)
        };
        let acts = column(acts.into_iter().map(act).collect()).spacing(6.0).padding(8.0);
        let acts = row(vec![acts.width(Size::Fixed(248.0)).fill(Role::Bar, Radius::L), spacer()]);
        let both = column(vec![lifted.lift(Elevation::High).scale(1.03), acts]).spacing(12.0);
        all.push(column(vec![both.near(thing)]).grow(1.0).key(2));
    }
    stack(all).cross(Cross::Stretch).grow(1.0)
}

/// Units of scrolling over which a large title becomes the bar's.
const FOLDED: f32 = 56.0;
/// How much smaller the bar's title is than the large one (the sizes of `Subheading` and `Title`; both follow the
/// user's text size alike).
const SMALLER: f32 = 18.0 / 28.0;

/// A page with a large title that shrinks into a glass bar as the page scrolls under it, in place of the title the window
/// shows. `side`: buttons at the bar's right end, there all the time. `foot`: a bar at the foot, or [`tabs`].
pub fn titled<M: Clone>(title: &str, side: Vec<View<M>>, content: Vec<View<M>>, foot: Option<View<M>>) -> View<M> {
    let fold =
        |dx: f32, scale: f32, fade: f32, from: f32, to: f32| Fold { by: FOLDED, dx, dy: 0.0, scale, fade, from, to };
    let line = |v: View<M>, left: f32| row(vec![v]).cross(Cross::Center).padding_each(left, 0.0, 0.0, 0.0).grow(1.0);
    let ends = |side: Vec<View<M>>| {
        let all = std::iter::once(spacer()).chain(side).collect();
        row(all).cross(Cross::Center).spacing(8.0).padding_each(0.0, 0.0, 8.0, 0.0).grow(1.0)
    };
    // Two titles: the large one goes to where the small one is, and there the small one, sharp at its size, takes over.
    let big = line(text(title).style(TextRole::Title).fold(fold(20.0, SMALLER, FOLDED * 0.8, 1.0, 0.0)), 0.0);
    let small = line(text(title).style(TextRole::Subheading).fold(fold(0.0, 1.0, FOLDED * 0.8, 0.0, 1.0)), 20.0);
    // And the buttons twice: on the sky in the sky's ink, on the glass in the glass's; one goes as the other comes.
    let come = FOLDED * 0.3;
    let on_sky = ends(side.clone()).fold(fold(0.0, 1.0, come, 1.0, 0.0));
    let glass = stack(vec![small, ends(side)]).cross(Cross::Stretch).grow(1.0);
    let glass = glass.fill(Role::Bar, Radius::Full).fold(fold(0.0, 1.0, come, 0.0, 1.0));
    let top = stack(vec![glass, big, on_sky]).cross(Cross::Stretch).height(Size::Fixed(BAR));
    let mut page = under_bars(Some(top), content, foot);
    page.props.title = true;
    page
}

/// A glass tab bar: a word for each part of the app, a lit pane behind the one in use that slides to the next. `m` says
/// what a tap on tab `i` means. Give it to [`under_bars`] or [`titled`] as the foot.
pub fn tabs<M>(names: &[&str], used: usize, m: impl Fn(usize) -> M) -> View<M> {
    let share = |n: usize| column(vec![]).width(Size::Grow(n as f32)).height(Size::Grow(1.0));
    let used = used.min(names.len().saturating_sub(1));
    let pane = share(1).fill(Role::Veil, Radius::Full);
    let under = row(vec![share(used), pane, share(names.len().saturating_sub(used + 1))]).grow(1.0);
    let tab = |(i, name): (usize, &&str)| {
        let word = text(*name).align(Align::Center);
        // More than three: smaller words, so that a long one stays on its line.
        let word = match (names.len() > 3, i == used) {
            (true, true) => word.style(TextRole::Label).bold(),
            (true, false) => word.style(TextRole::Label),
            (false, true) => word.style(TextRole::Subheading),
            (false, false) => word.style(TextRole::Body),
        };
        share(1).main(Main::Center).cross(Cross::Stretch).with(vec![word]).on_tap(m(i))
    };
    let over = row(names.iter().enumerate().map(tab).collect()).cross(Cross::Stretch).grow(1.0);
    let bar = stack(vec![under, over]).cross(Cross::Stretch).height(Size::Fixed(BAR));
    bar.padding(6.0).fill(Role::Bar, Radius::Full)
}

/// A few choices side by side, the one in use lit: which part of a page, which period of a chart. `m` says what a tap on
/// choice `i` means. (The parts of a whole app go in [`tabs`].)
pub fn choices<M>(names: &[&str], used: usize, m: impl Fn(usize) -> M) -> View<M> {
    let one = |(i, name): (usize, &&str)| {
        let word = text(*name).style(TextRole::Subheading).align(Align::Center);
        let v = |ink| column(vec![word.color(ink)]).cross(Cross::Stretch).main(Main::Center).grow(1.0).on_tap(m(i));
        match i == used {
            true => v(Role::OnAccentSoft).fill(Role::AccentSoft, Radius::Full),
            false => v(Role::OnSurface),
        }
    };
    let all = row(names.iter().enumerate().map(one).collect()).cross(Cross::Stretch);
    all.height(Size::Fixed(56.0)).padding(4.0).spacing(4.0).fill(Role::Veil, Radius::Full)
}

/// Choices side by side, any number of them, the one in use lit; more than fit are scrolled to. `m` says what a tap on
/// choice `i` means.
pub fn chips<M>(names: &[&str], used: usize, m: impl Fn(usize) -> M) -> View<M> {
    let one = |(i, name): (usize, &&str)| {
        let word = text(*name).style(TextRole::Label).bold().align(Align::Center);
        let v = |ink| column(vec![word.color(ink)]).main(Main::Center).padding_each(18.0, 0.0, 18.0, 0.0).on_tap(m(i));
        match i == used {
            true => v(Role::OnAccentSoft).fill(Role::AccentSoft, Radius::Full),
            false => v(Role::OnSurface).fill(Role::Veil, Radius::Full),
        }
    };
    let all = row(names.iter().enumerate().map(one).collect()).cross(Cross::Stretch).spacing(8.0);
    all.height(Size::Fixed(48.0)).scroll()
}

/// The round box of a line on a list: ticked or not; `m` says what a tap means (it does not change by itself).
pub fn check<M>(on: bool, m: M) -> View<M> {
    let tick = text(if on { "✓" } else { "" }).text_size(15.0).bold().color(Role::OnAccent).align(Align::Center);
    let fill = if on { Role::Accent } else { Role::Veil };
    let ring = column(vec![tick]).main(Main::Center).size(26.0, 26.0).fill(fill, Radius::Full);
    column(vec![ring]).cross(Cross::Center).main(Main::Center).size(48.0, 48.0).on_tap(m)
}

/// A text field with `words` in it, `hint` where there are none. `m` says what the typing means: keep the text it is
/// given ([`Typed`]). [`View::typed`] makes one of any look.
pub fn field<M>(words: &str, hint: &str, m: impl Fn(Typed) -> M + 'static) -> View<M> {
    let f = Field { text: words.into(), hint: hint.into(), ..Default::default() };
    let look = text("").style(TextRole::BodyLarge).padding_each(16.0, 14.0, 16.0, 14.0);
    look.fill(Role::Surface, Radius::M).typed(f, m)
}

/// A switch that is on or off; `m` says what a tap means (it does not change by itself).
pub fn switch<M>(on: bool, m: M) -> View<M> {
    let knob = column(vec![]).size(26.0, 26.0).fill(if on { Role::OnAccent } else { Role::OnSurfaceDim }, Radius::Full);
    let track = row(if on { vec![spacer(), knob] } else { vec![knob, spacer()] }).cross(Cross::Center).padding(4.0);
    let track = track.size(56.0, 34.0).fill(if on { Role::Accent } else { Role::Veil }, Radius::Full);
    // (The finger gets more room than the eye.)
    column(vec![track]).cross(Cross::Center).main(Main::Center).size(64.0, 56.0).on_tap(m)
}

/// A key of a [`pad`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pad {
    Digit(u8),
    /// The key left of the 0, with the words it was given.
    Extra,
    Delete,
}

/// A number pad: 1 to 9, then `extra` (empty: no key there), 0 and Delete.
pub fn pad<M>(extra: &str, m: impl Fn(Pad) -> M) -> View<M> {
    let key = |k: Pad| {
        let (words, size) = match k {
            Pad::Digit(d) => (d.to_string(), 26.0),
            Pad::Extra => (extra.to_string(), 20.0),
            Pad::Delete => ("Delete".to_string(), 15.0),
        };
        if words.is_empty() {
            return spacer();
        }
        let face = column(vec![text(words).text_size(size)]).cross(Cross::Center).main(Main::Center).grow(1.0);
        face.fill(if matches!(k, Pad::Digit(_)) { Role::Veil } else { Role::Surface }, Radius::M).on_tap(m(k))
    };
    let line = |keys: [Pad; 3]| {
        row(keys.into_iter().map(key).collect()).cross(Cross::Stretch).height(Size::Fixed(56.0)).spacing(10.0)
    };
    let digits = |a: u8| line([Pad::Digit(a), Pad::Digit(a + 1), Pad::Digit(a + 2)]);
    column(vec![digits(1), digits(4), digits(7), line([Pad::Extra, Pad::Digit(0), Pad::Delete])]).spacing(10.0)
}

/// A bar chart `high` units high: a bar for each value, the highest as high as the chart, one of nothing a mark on the
/// ground line. With a bar `picked` the others step back; `m` says what a tap on bar `i` (anywhere above or on it)
/// means. The system's own charts (Settings, Activity) look the same.
pub fn chart<M>(values: &[f32], picked: Option<usize>, high: f32, m: impl Fn(usize) -> M) -> View<M> {
    let value = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let most = values.iter().copied().map(value).fold(0.0, f32::max);
    let bar = |(i, v): (usize, &f32)| {
        let (v, back) = (value(*v), picked.is_some_and(|p| p != i));
        let tall = if v > 0.0 { (high * v / most).clamp(9.0_f32.min(high), high) } else { 3.0 };
        let lit = row(vec![]).height(Size::Fixed(tall));
        let lit = lit.fill(if v > 0.0 { Role::Accent } else { Role::OnSurfaceFaint }, Radius::Xs);
        let lit = lit.opacity(if back { 0.35 } else { 1.0 });
        column(vec![spacer(), lit]).cross(Cross::Stretch).padding_each(1.5, 0.0, 1.5, 0.0).grow(1.0).on_tap(m(i))
    };
    row(values.iter().enumerate().map(bar).collect()).cross(Cross::Stretch).height(Size::Fixed(high + 16.0))
}

impl<M> View<M> {
    fn with(mut self, children: Vec<View<M>>) -> Self {
        self.children = children;
        self
    }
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

    /// Makes a [`text`] of any look a text field: the system draws the cursor and the keyboard, `m` says what the typing
    /// means. The field shows `f.text`: keep what was typed, or it goes back to what it was. [`field`] is the ready-made
    /// one.
    pub fn typed(mut self, f: Field, m: impl Fn(Typed) -> M + 'static) -> Self {
        self.props.field = Some(f);
        self.typed = Some(Heard(Rc::new(m)));
        self
    }
    fn in_field(mut self, f: impl FnOnce(&mut Field)) -> Self {
        self.props.field.as_mut().map(f);
        self
    }
    /// A [`field`] of many lines: Enter begins a new one.
    pub fn many(self) -> Self {
        self.in_field(|f| f.many = true)
    }
    /// The word on the keyboard's Enter while a finger is in this [`field`].
    pub fn enter(self, e: Enter) -> Self {
        self.in_field(|f| f.enter = e)
    }
    /// Whether the app wants the keyboard on this [`field`]: it opens when this becomes true, and goes when it is no more.
    pub fn focus(self, yes: bool) -> Self {
        self.in_field(|f| f.focus = yes)
    }
    /// Most bytes of text in this [`field`].
    pub fn limit(self, bytes: u32) -> Self {
        self.in_field(|f| f.limit = bytes)
    }
    /// A [`field`] for a number: the keyboard opens on its numbers.
    pub fn digits(self) -> Self {
        self.in_field(|f| f.digits = true)
    }
    /// A [`field`] drawn as dots, whose text cannot be copied.
    pub fn secret(self) -> Self {
        self.in_field(|f| f.secret = true)
    }

    /// A long press: once, when a finger has rested on it; no tap follows.
    pub fn on_long(mut self, m: M) -> Self {
        self.held = Some(m);
        self
    }
    /// A finger can pull it down, as a sheet: the system moves it, and sends `m` when it is let go far or fast enough.
    pub fn on_pull(mut self, m: M) -> Self {
        self.pulled = Some(m);
        self
    }
    /// Placed where the view with this [`View::morph`] is on the screen, inside its parent.
    pub fn near(mut self, thing: u64) -> Self {
        self.props.near = thing;
        self
    }
    /// Moves, scales and fades with the scrolling view beside it: see [`Fold`].
    pub fn fold(mut self, f: Fold) -> Self {
        self.props.fold = Some(f);
        self
    }
    /// When a screen changes, what leaves flows into what comes by itself: a card into a card like it, words into words
    /// (the same [`View::morph`] on two says which into which). This view and what it holds do not: they come and go
    /// where they are.
    pub fn apart(mut self) -> Self {
        self.props.apart = true;
        self
    }
    /// The page's own title: the window shows none above the page while there is one.
    pub fn is_title(mut self) -> Self {
        self.props.title = true;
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
    fn reach(&mut self, n: Node, held: u32, pulled: u32) -> io::Result<()>;
    fn near(&mut self, n: Node, thing: u64) -> io::Result<()>;
    fn fold(&mut self, n: Node, f: Option<Fold>) -> io::Result<()>;
    fn title(&mut self, n: Node, on: bool) -> io::Result<()>;
    fn apart(&mut self, n: Node, on: bool) -> io::Result<()>;
    fn field(&mut self, n: Node, f: &Field) -> io::Result<()>;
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
    fn reach(&mut self, n: Node, held: u32, pulled: u32) -> io::Result<()> {
        crate::App::reach(self, n, held, pulled)
    }
    fn near(&mut self, n: Node, thing: u64) -> io::Result<()> {
        crate::App::near(self, n, thing)
    }
    fn fold(&mut self, n: Node, f: Option<Fold>) -> io::Result<()> {
        crate::App::fold(self, n, f)
    }
    fn field(&mut self, n: Node, f: &Field) -> io::Result<()> {
        crate::App::field(self, n, f)
    }
    fn title(&mut self, n: Node, on: bool) -> io::Result<()> {
        crate::App::title(self, n, on)
    }
    fn apart(&mut self, n: Node, on: bool) -> io::Result<()> {
        crate::App::apart(self, n, on)
    }
}

/// In a Tapped tag: not a tap on the node but a long press, or that it was pulled down. (Nodes are counted from 1; no
/// app gets this far.)
const HELD: u32 = 1 << 30;
const PULLED: u32 = 1 << 31;

/// A node as the system has it.
struct Kept {
    node: Node,
    key: Option<u64>,
    props: Props,
    tapped: bool,
    /// It takes a long press, and a pull down.
    reach: (bool, bool),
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
            && self.props.field.is_some() == p.field.is_some()
    }

    /// The owner typed `text` in the field `n`, here or under it.
    fn typed_in(&mut self, n: Node, text: &str) {
        match &mut self.props.field {
            Some(f) if self.node == n => f.text = text.into(),
            _ => self.children.iter_mut().for_each(|k| k.typed_in(n, text)),
        }
    }
}

/// The screen as last sent, and what each node's tap means.
struct Screen<M> {
    top: Vec<Kept>,
    taps: HashMap<u32, M>,
    keys: HashMap<u64, Node>,
    typed: HashMap<u32, Heard<M>>,
    /// Edits of this turn.
    sent: usize,
}

impl<M> Default for Screen<M> {
    fn default() -> Self {
        Screen { top: vec![], taps: HashMap::new(), keys: HashMap::new(), typed: HashMap::new(), sent: 0 }
    }
}

impl<M: Clone> Screen<M> {
    /// Makes the system's tree show `v`: how many edits that took.
    fn show(&mut self, w: &mut impl Wire, v: View<M>) -> io::Result<usize> {
        self.taps.clear();
        self.keys.clear();
        self.typed.clear();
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
        let View { key, props, tap, held, pulled, typed, children } = v;
        let (node, was, tapped, reached, under) = match old {
            Some(k) => (k.node, Some(k.props), k.tapped, k.reach, k.children),
            None => {
                self.sent += 1;
                (w.add(at, n)?, None, false, (false, false), vec![])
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
        if props.near != was.near {
            w.near(node, props.near)?;
            self.sent += 1;
        }
        if props.fold != was.fold {
            w.fold(node, props.fold)?;
            self.sent += 1;
        }
        if props.title != was.title {
            w.title(node, props.title)?;
            self.sent += 1;
        }
        if props.apart != was.apart {
            w.apart(node, props.apart)?;
            self.sent += 1;
        }
        if let Some(f) = props.field.as_ref().filter(|_| props.field != was.field) {
            w.field(node, f)?;
            self.sent += 1;
        }
        if let Some(t) = typed {
            self.typed.insert(node.0, t);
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
        let reach = (held.is_some(), pulled.is_some());
        if reach != reached {
            let tag = |yes: bool, kind: u32| if yes { node.0 | kind } else { 0 };
            w.reach(node, tag(reach.0, HELD), tag(reach.1, PULLED))?;
            self.sent += 1;
        }
        for (m, kind) in [(held, HELD), (pulled, PULLED)] {
            if let Some(m) = m {
                self.taps.insert(node.0 | kind, m);
            }
        }
        let tapped = tap.is_some();
        if let Some(m) = tap {
            self.taps.insert(node.0, m);
        }
        if let Some(k) = key {
            self.keys.insert(k, node);
        }
        let children = self.children(w, node, under, children)?;
        Ok(Kept { node, key, props, tapped, reach, children })
    }
}

/// A running app, moved on one event at a time ([`run`] does it in a loop).
pub struct Opened<A: App> {
    name: String,
    a: A,
    app: crate::App,
    screen: Screen<A::Msg>,
}

impl<A: App> Opened<A> {
    /// Connects and takes up what an earlier run saved.
    pub fn new(name: &str, mut a: A) -> io::Result<Self> {
        let mut app = crate::App::connect(name)?;
        // No folder (a run outside an installed app), or nothing saved: as it is.
        if let Ok(Some(b)) = crate::data::read(STATE, STATE_MAX) {
            a.restore(&b);
        }
        let screen = Screen::default();
        a.start(&mut Sys { app: &mut app, keys: &screen.keys })?;
        Ok(Opened { name: name.into(), a, app, screen })
    }

    /// Shows the screen for the state as it is now: what differs is sent.
    pub fn show(&mut self) -> io::Result<()> {
        let v = self.a.view(self.app.size());
        if self.screen.show(&mut self.app, v)? > 0 {
            self.app.commit()?;
        }
        Ok(())
    }

    /// Waits for what happens next and lets the app answer; false when its window was closed.
    pub fn step(&mut self) -> io::Result<bool> {
        let e = self.app.wait()?;
        // What the system shows is what was typed: the next screen says it only when the app made it another.
        if let Event::Typed { field, text, .. } = &e {
            self.screen.top.iter_mut().for_each(|k| k.typed_in(*field, text));
        }
        let mut sys = Sys { app: &mut self.app, keys: &self.screen.keys };
        match e {
            Event::Close => return Ok(false),
            // A tap on something that went meanwhile means nothing.
            Event::Tapped(n) => {
                if let Some(m) = self.screen.taps.get(&n).cloned() {
                    self.a.update(m, &mut sys)?;
                }
            }
            Event::Typed { field, text, enter } => {
                if let Some(h) = self.screen.typed.get(&field.0).cloned() {
                    self.a.update((h.0)(Typed { text, enter }), &mut sys)?;
                }
            }
            e => {
                let hidden = matches!(e, Event::Hidden);
                self.a.event(e, &mut sys)?;
                if hidden {
                    self.keep();
                }
            }
        }
        Ok(true)
    }

    fn keep(&self) {
        let Some(b) = self.a.save() else { return };
        let kept = if b.len() <= STATE_MAX {
            crate::data::write(STATE, &b)
        } else {
            Err(io::Error::other(format!("{} KiB is more than the kit keeps", b.len() / 1024)))
        };
        if let Err(e) = kept {
            eprintln!("{}: its state is not kept: {e}", self.name);
        }
    }
}

/// Runs the app until its window is closed.
pub fn run<A: App>(name: &str, a: A) -> io::Result<()> {
    let mut o = Opened::new(name, a)?;
    loop {
        o.show()?;
        if !o.step()? {
            return Ok(());
        }
    }
}

/// [`run`] for an app's `main`: says what went wrong and ends.
#[cfg(unix)]
pub fn main<A: App>(name: &str, a: A) {
    if let Err(e) = run(name, a) {
        eprintln!("{name}: {e}");
        std::process::exit(1);
    }
}

/// In the browser an app's `main` only hands the app over: the page's frames move it on.
#[cfg(not(unix))]
pub fn main<A: App + 'static>(name: &str, a: A) {
    match Opened::new(name, a) {
        Ok(o) => STARTED.set(Some(Box::new(o))),
        Err(e) => println!("{name}: {e}"),
    }
}

#[cfg(not(unix))]
thread_local! {
    /// The app [`main`] was last called for.
    pub static STARTED: std::cell::Cell<Option<Box<dyn Program>>> = const { std::cell::Cell::new(None) };
}

/// An app of any kind, moved on by the page.
#[cfg(not(unix))]
pub trait Program {
    /// Takes in all that has come, then shows what changed; false when it ended.
    fn turn(&mut self) -> bool;
}

#[cfg(not(unix))]
impl<A: App> Program for Opened<A> {
    fn turn(&mut self) -> bool {
        let mut changed = self.screen.top.is_empty();
        loop {
            match self.step() {
                Ok(true) => changed = true,
                Ok(false) => return false,
                // Nothing more has come (a queue in memory cannot fail in another way).
                Err(_) => return !changed || self.show().is_ok(),
            }
        }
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
        fn field(&mut self, n: Node, f: &Field) -> io::Result<()> {
            self.at(n, "field").0.field = Some(f.clone());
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
        fn reach(&mut self, n: Node, held: u32, pulled: u32) -> io::Result<()> {
            assert!((held == 0 || held == n.0 | HELD) && (pulled == 0 || pulled == n.0 | PULLED));
            self.at(n, "reach");
            Ok(())
        }
        fn near(&mut self, n: Node, thing: u64) -> io::Result<()> {
            self.at(n, "near").0.near = thing;
            Ok(())
        }
        fn fold(&mut self, n: Node, f: Option<Fold>) -> io::Result<()> {
            self.at(n, "fold").0.fold = f;
            Ok(())
        }
        fn title(&mut self, n: Node, on: bool) -> io::Result<()> {
            self.at(n, "title").0.title = on;
            Ok(())
        }
        fn apart(&mut self, n: Node, on: bool) -> io::Result<()> {
            self.at(n, "apart").0.apart = on;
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
    fn a_sheet_and_a_menu_come_over_a_page_that_stays() {
        let (mut s, mut t) = (Screen::default(), Tree::new());
        let page = || column(vec![text("row").morph(7).on_long(3)]);
        edits(&mut s, &mut t, sheet(page(), None, 9));
        assert_eq!(s.taps.values().copied().collect::<Vec<_>>(), [3]);
        let open = edits(&mut s, &mut t, sheet(page(), Some(card_over(vec![text("more")])), 9));
        assert!(!open.iter().any(|e| e.starts_with("remove") || e.ends_with(" 2")), "{open:?}");
        // The veil's tap and the sheet's pull both close it.
        let mut means: Vec<u8> = s.taps.values().copied().collect();
        means.sort_unstable();
        assert_eq!(means, [3, 9, 9]);
        assert_eq!(edits(&mut s, &mut t, sheet(page(), None, 9)).len(), 2);
        let acts = || vec![("Copy".to_string(), 1), ("Delete".to_string(), 2)];
        let about = || Some(About { thing: 7, lifted: text("row"), acts: acts() });
        let open = edits(&mut s, &mut t, menu(page(), about(), 9));
        assert!(open.iter().any(|e| e.starts_with("near")) && !open.iter().any(|e| e.starts_with("remove")));
    }

    #[test]
    fn the_pane_of_a_tab_bar_slides_and_a_titled_page_says_so() {
        let (mut s, mut t) = (Screen::default(), Tree::new());
        edits(&mut s, &mut t, tabs(&["One", "Two", "Three"], 0, |i| i as u8));
        let turn = edits(&mut s, &mut t, tabs(&["One", "Two", "Three"], 2, |i| i as u8));
        // The room beside the pane, and the two words that change.
        assert_eq!(turn.len(), 4, "{turn:?}");
        assert!(turn.iter().all(|e| e.starts_with("layout") || e.starts_with("label")));
        let v: View<u8> = titled("Notes", vec![], vec![text("words")], None);
        assert!(v.props.title && !v.props.apart && column::<u8>(vec![]).apart().props.apart);
        let st = style::Theme::default().resolve(&style::Choices::default(), None);
        let ratio = st.text(TextRole::Subheading).size / st.text(TextRole::Title).size;
        assert!((SMALLER - ratio).abs() < 0.01, "{ratio}");
    }

    #[test]
    fn choices_light_the_one_in_use_and_a_chart_takes_any_numbers() {
        let c = choices(&["Day", "Week"], 1, |i| i as u8);
        assert!(c.children[0].props.fill.is_none() && c.children[1].props.fill.is_some());
        let high = |v: &View<u8>, i: usize| v.children[i].children[1].props.layout.height;
        let v = chart(&[0.0, 5.0, 10.0, f32::NAN, -3.0, 0.001], Some(2), 100.0, |i| i as u8);
        assert_eq!([0, 1, 2, 3, 4, 5].map(|i| high(&v, i)), [3.0, 50.0, 100.0, 3.0, 3.0, 9.0]);
        assert_eq!([1, 2].map(|i| v.children[i].children[1].props.look.0), [0.35, 1.0]);
        for odd in [&[][..], &[0.0], &[f32::INFINITY, 1.0]] {
            chart(odd, Some(9), 4.0, |i| i as u8);
        }
        // Another bar picked: two looks change, nothing is made anew.
        let (mut s, mut t) = (Screen::default(), Tree::new());
        edits(&mut s, &mut t, chart(&[1.0, 2.0, 3.0], Some(0), 100.0, |i| i as u8));
        let turn = edits(&mut s, &mut t, chart(&[1.0, 2.0, 3.0], Some(1), 100.0, |i| i as u8));
        assert!(turn.len() == 2 && turn.iter().all(|e| e.starts_with("look")), "{turn:?}");
    }

    #[test]
    fn a_page_leaves_room_for_the_bars_it_has() {
        let pads = |top: bool, foot: Option<f32>| {
            let foot = foot.map(|h| bar::<u8>(vec![]).height(Size::Fixed(h)));
            let v = under_bars(top.then(|| bar(vec![])), vec![text("words")], foot);
            let (outer, p) = (v.children[0].props.layout, v.children[0].children[0].props.layout);
            assert_eq!((p.scroll, outer.padding[1]), (1, if top { BAR * 0.5 } else { 0.0 }));
            (outer.padding[1] + p.padding[1], p.padding[3], v.children[1].children.len())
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

    #[test]
    fn a_field_is_said_again_only_when_the_app_makes_it_another_text() {
        let (mut t, mut s) = (Tree::new(), Screen::default());
        let page =
            |words: &str| column(vec![field(words, "Name", |t| t.text.len()).many().enter(Enter::Next).limit(9)]);
        s.show(&mut t, page("")).unwrap();
        let n = Node(*s.typed.keys().next().unwrap());
        assert_eq!((s.typed[&n.0].0)(Typed { text: "abc".into(), enter: false }), 3);
        s.top.iter_mut().for_each(|k| k.typed_in(n, "abc"));
        assert_eq!(s.show(&mut t, page("abc")).unwrap(), 0);
        assert_eq!(s.show(&mut t, page("ABC")).unwrap(), 1);
        let f = t.nodes[&n.0].0.field.clone().unwrap();
        assert!(f.text == "ABC" && f.many && f.enter == Enter::Next && f.limit == 9);
    }
}
