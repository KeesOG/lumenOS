//! Views (D32): a UI is a tree of plain data built by `view(&State)`; sizes are in units (`Ui::unit` pixels each).

use crate::spring::Spring;
pub use render::{Align, FontRef};
use std::rc::Rc;

/// How children are stacked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Top to bottom.
    Column,
    /// Left to right.
    Row,
    /// On top of each other, back to front.
    Stack,
}

/// Where children sit across the stacking direction (and, in a Stack, in both directions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cross {
    Start,
    Center,
    End,
    /// As wide (Column) or tall (Row) as the parent's content.
    Stretch,
}

/// Where the children sit along the stacking direction when there is room left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Main {
    Start,
    Center,
    End,
    /// The room between the children.
    Between,
}

/// One side's size rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    /// As big as the content.
    Auto,
    /// This many units.
    Fixed(f32),
    /// A share of the room left along the parent's direction (weight); across it, as much as there is.
    Grow(f32),
}

/// A rounded, filled box behind the view's children (a card), with its shadow when `elevation` > 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    pub color: [f32; 4],
    pub radius: f32,
    pub elevation: f32,
    /// Living glass (D121): what lies behind shows through, blurred by `[0]` and bent at the edge by `[1]` units,
    /// `color` its tint (alpha: how much). None: a card of `color`.
    pub glass: Option<[f32; 2]>,
    /// A wash: the flat colour alone, with no sheen and no rim (what dims the screen behind something).
    pub wash: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub font: FontRef,
    pub size: f32,
    pub color: [f32; 4],
    pub align: Align,
    /// Living type (D127): the weight it is set in (None: the font's own), and how much heavier it is while
    /// the control it is in shows pressed. A change of either moves on a spring. Only a variable font moves.
    pub weight: Option<f32>,
    pub firm: f32,
}

/// A finger resting on a view with [`View::on_hold`] sends its message after this long (s)…
pub const HOLD_FIRST: f64 = 0.45;
/// …then again this often (s) until it lifts.
pub const HOLD_REPEAT: f64 = 0.07;

/// A finger dragging a view: totals since it went down, in units; velocity in units per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub phase: Phase,
    pub dx: f32,
    pub dy: f32,
    pub vx: f32,
    pub vy: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Move,
    /// Lifted: the view's springs take over with the finger's velocity.
    End,
}

/// How a view changes while the page beside it scrolls from its start to `by` units further ([`View::fold`]): as laid
/// out at the start, moved by `to` and scaled to `scale` (its left edge's middle the fixed point) at the end. Its
/// opacity goes from `opacity[0]` to `opacity[1]` over the stretch from `fade` units to `by`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fold {
    pub by: f32,
    pub to: [f32; 2],
    pub scale: f32,
    pub fade: f32,
    pub opacity: [f32; 2],
}

impl Fold {
    /// Scrolled `pos` units: how far along (0 to 1), and the opacity there.
    pub fn at(&self, pos: f32) -> (f32, f32) {
        let share = |from: f32| {
            if self.by > from { ((pos - from) / (self.by - from)).clamp(0.0, 1.0) } else { f32::from(pos >= self.by) }
        };
        let [a, b] = self.opacity;
        (share(0.0), a + (b - a) * share(self.fade))
    }
}

/// Where in the text it is in a view stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Before this byte.
    Caret(usize),
    /// Over the bytes from one to another: which of the three pieces ([`View::over_chars`]).
    Over(usize, usize, u8),
}

/// How a finger was on a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Tap,
    Long,
}

/// Turns a finger on a text into the app's message.
pub type OnText<M> = Rc<dyn Fn(usize, Press) -> M>;
/// Turns the byte a grip is dragged to into the app's message.
pub type OnGrip<M> = Rc<dyn Fn(usize) -> M>;

/// Turns a drag into the app's message.
pub type OnDrag<M> = Rc<dyn Fn(Drag) -> M>;

pub struct View<M> {
    /// The layout's own note: what it wants, in the layout under way.
    pub(crate) measured: crate::layout::Measured,
    pub key: Option<u64>,
    pub axis: Axis,
    pub cross: Cross,
    pub main: Main,
    pub width: Size,
    pub height: Size,
    /// Left, top, right, bottom.
    pub padding: [f32; 4],
    pub spacing: f32,
    pub fill: Option<Fill>,
    pub label: Option<Label>,
    /// Pixels drawn elsewhere (D65: an app's own surface), over the fill, from the frame's top-left corner.
    pub pixels: Option<render::Pixels>,
    pub opacity: f32,
    pub scale: f32,
    /// Moved by this many units after layout, its children with it (the room it takes stays where it was).
    pub offset: [f32; 2],
    /// None: inherited (the mode's default at the root).
    pub spring: Option<Spring>,
    pub on_tap: Option<M>,
    /// Sent while a finger rests on the view: once after [`HOLD_FIRST`] s, then every [`HOLD_REPEAT`] s until it
    /// lifts (a key that repeats); a tap that held does not tap too.
    pub on_hold: Option<M>,
    /// Sent once when a finger has rested on the view for [`HOLD_FIRST`] s ([`View::on_long`]).
    pub on_long: Option<M>,
    pub on_drag: Option<OnDrag<M>>,
    /// `on_drag` takes only drags that start sideways ([`View::on_drag_across`]).
    pub across: bool,
    /// Out of reach (a disabled control): a finger on it or on anything inside it taps, holds and presses
    /// nothing, and the touch ends there (it does not reach what is behind). Drags and scrolling still pass.
    pub disabled: bool,
    /// A finger on it reaches nothing behind it, no tap and no scrolling ([`View::solid`]).
    pub solid: bool,
    /// It and what it holds come and go by themselves, never out of or into another view ([`View::apart`]).
    pub apart: bool,
    /// Units a scrolling view inside it that ends at its foot goes on showing below that ([`View::spill`]).
    pub spill: f32,
    /// The thing this view stands for (D122): a view that arrives with the id of one already there grows out of
    /// that one, and shrinks back into it when it leaves, in place of fading where it is. See [`View::morph`].
    pub morph: Option<u64>,
    /// How it does that: opening like a box, not growing as a whole. See [`View::unfold`].
    pub unfold: bool,
    /// Placed where the view marked as this thing is ([`View::near`]).
    pub near: Option<u64>,
    /// Placed before this byte of the text of the view it is in ([`View::at_char`]), or over some of it.
    pub spot: Option<Spot>,
    /// A finger on this text says at which byte ([`View::on_text`]).
    pub on_text: Option<OnText<M>>,
    /// It is a part of a longer text, from this byte on ([`View::part`]).
    pub part: Option<usize>,
    /// Dragged, it says which byte of the text it is in the finger means ([`View::on_grip`]).
    pub on_grip: Option<OnGrip<M>>,
    /// Scrolled into sight when it comes and whenever this number changes ([`View::show`]).
    pub show: Option<u64>,
    /// Its card covers the whole screen, whatever room it has ([`View::cover`]).
    pub cover: bool,
    /// Changes with how far the page beside it is scrolled ([`View::fold`]).
    pub fold: Option<Fold>,
    /// Scrolls its children along its axis (Column: up and down, Row: sideways) inside its frame, which clips them.
    pub scroll: bool,
    /// Rows built on demand (a long list): only those near the viewport exist; see [`list`].
    pub lazy: Option<Lazy<M>>,
    pub children: Vec<View<M>>,
}

/// A lazy list's rows: `count` of them, each `extent` units long along the list (spacing included), built by
/// `row(i)` when near the viewport.
pub struct Lazy<M> {
    pub count: usize,
    pub extent: f32,
    pub row: Rc<dyn Fn(usize) -> View<M>>,
}

impl<M> View<M> {
    fn new(axis: Axis, children: Vec<View<M>>) -> View<M> {
        View {
            key: None,
            axis,
            cross: Cross::Stretch,
            main: Main::Start,
            width: Size::Auto,
            height: Size::Auto,
            padding: [0.0; 4],
            spacing: 0.0,
            fill: None,
            label: None,
            pixels: None,
            opacity: 1.0,
            scale: 1.0,
            offset: [0.0; 2],
            spring: None,
            on_tap: None,
            on_hold: None,
            on_long: None,
            on_drag: None,
            across: false,
            disabled: false,
            solid: false,
            apart: false,
            spill: 0.0,
            morph: None,
            unfold: false,
            near: None,
            spot: None,
            on_text: None,
            on_grip: None,
            part: None,
            show: None,
            cover: false,
            fold: None,
            scroll: false,
            lazy: None,
            measured: Default::default(),
            children,
        }
    }

    /// A stable identity among its siblings (lists that reorder): the view keeps its layers and motion.
    pub fn key(mut self, k: u64) -> Self {
        self.key = Some(k);
        self
    }
    pub fn cross(mut self, c: Cross) -> Self {
        self.cross = c;
        self
    }
    pub fn main(mut self, m: Main) -> Self {
        self.main = m;
        self
    }
    pub fn width(mut self, s: Size) -> Self {
        self.width = s;
        self
    }
    pub fn height(mut self, s: Size) -> Self {
        self.height = s;
        self
    }
    /// Fixed width and height.
    pub fn size(self, w: f32, h: f32) -> Self {
        self.width(Size::Fixed(w)).height(Size::Fixed(h))
    }
    /// A share of the room left along the parent's direction.
    pub fn grow(mut self, weight: f32) -> Self {
        self.width = Size::Grow(weight);
        self.height = Size::Grow(weight);
        self
    }
    pub fn padding(mut self, p: f32) -> Self {
        self.padding = [p; 4];
        self
    }
    pub fn padding_each(mut self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        self.padding = [left, top, right, bottom];
        self
    }
    pub fn spacing(mut self, s: f32) -> Self {
        self.spacing = s;
        self
    }
    pub fn fill(mut self, color: [f32; 4], radius: f32, elevation: f32) -> Self {
        self.fill = Some(Fill { color, radius, elevation, glass: None, wash: false });
        self
    }
    /// A flat colour over the view's box, with none of a card's sheen or rim: what dims the screen behind a
    /// sheet, a menu or the lock.
    pub fn wash(mut self, color: [f32; 4]) -> Self {
        self.fill = Some(Fill { color, radius: 0.0, elevation: 0.0, glass: None, wash: true });
        self
    }
    /// A glass pane (D121): what lies behind it blurred by `blur` units and bent at its edge by `bend`, tinted by
    /// `tint` (its alpha: how much), its rim lit by the scene's light.
    pub fn glass(mut self, tint: [f32; 4], radius: f32, blur: f32, bend: f32) -> Self {
        self.fill = Some(Fill { color: tint, radius, elevation: 0.0, glass: Some([blur, bend]), wash: false });
        self
    }
    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity = o;
        self
    }
    /// Moves the view and its children by (dx, dy) units after layout (a dragged view).
    pub fn offset(mut self, dx: f32, dy: f32) -> Self {
        self.offset = [dx, dy];
        self
    }
    /// Scale around the view's centre, its children included.
    pub fn scale(mut self, s: f32) -> Self {
        self.scale = s;
        self
    }
    /// How changes of this view and its children move (`Spring::NONE`: they jump, e.g. under a finger).
    pub fn spring(mut self, s: Spring) -> Self {
        self.spring = Some(s);
        self
    }
    /// Out of reach: see [`View::disabled`] (the field). How it looks is the caller's (the style's dimming).
    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }
    /// A finger on this view is on it alone: what lies behind (a list under a bar) gets no tap and does not scroll.
    /// What it is in still does.
    pub fn solid(mut self) -> Self {
        self.solid = true;
        self
    }
    /// When a screen changes, what leaves becomes what comes (D156): a card the nearest card like it, words the nearest
    /// words. This view and what it holds do not: they fade where they are. (To say which becomes which: [`View::morph`]
    /// with one id on both.)
    pub fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
    /// What scrolls in it, down to its foot, is not cut off there but `units` lower (past a bar that floats over the
    /// foot, to the screen's edge). Where things are, and how far they scroll, stays the same.
    pub fn spill(mut self, units: f32) -> Self {
        self.spill = units;
        self
    }
    /// Marks the view as "the thing" `id` (D122: what is tapped becomes what it opens). Give the same id to the
    /// small view (an icon, a row) and to what it opens (a window, a page): the new one grows out of the one
    /// that is there, on its spring, and shrinks back into it when it goes. With no other view of that id on
    /// screen, the view comes and goes as any other.
    pub fn morph(mut self, id: u64) -> Self {
        self.morph = Some(id);
        self
    }
    /// The same for a view that opens out of one on the same page (a row, a button, a tile): its card starts as the
    /// other's box and opens to its own, what it holds starts at the box's top and is cut off where the box ends. So
    /// a row as wide as its page opens too. In a view that is on its way itself, it goes with that.
    pub fn unfold(mut self, id: u64) -> Self {
        (self.morph, self.unfold) = (Some(id), true);
        self
    }

    /// For a child of a text: a cursor. It stands before that byte, as high as the line and as wide as it says.
    pub fn at_char(mut self, byte: usize) -> Self {
        self.spot = Some(Spot::Caret(byte));
        self
    }

    /// For a child of a text: one of the three pieces that cover its bytes `from` to `to`: 0 on the first line, 1 the
    /// whole lines between, 2 on the last. A piece there is nothing for is empty.
    pub fn over_chars(mut self, from: usize, to: usize, piece: u8) -> Self {
        self.spot = Some(Spot::Over(from, to, piece));
        self
    }

    /// For a text: a tap or a long press on it sends what `f` makes of the byte under the finger.
    pub fn on_text(mut self, f: impl Fn(usize, Press) -> M + 'static) -> Self {
        self.on_text = Some(Rc::new(f));
        self
    }

    /// For a text that is one of several under each other which together are a longer one: it starts at byte `from` of
    /// that. A change is then laid out and painted in its own part. [`View::on_text`] goes on what holds them, and it
    /// and [`View::on_grip`] say bytes of the longer text; what stands in a part counts from the part's start.
    pub fn part(mut self, from: usize) -> Self {
        self.part = Some(from);
        self
    }

    /// For a view placed in a text ([`View::at_char`]), or in one that is: a finger that drags it sends the byte it is
    /// dragged to, as if the finger held the middle of that line.
    pub fn on_grip(mut self, f: impl Fn(usize) -> M + 'static) -> Self {
        self.on_grip = Some(Rc::new(f));
        self
    }

    /// Keeps it in sight: what it scrolls in goes to where it shows, when it comes and whenever `n` changes.
    pub fn show(mut self, n: u64) -> Self {
        self.show = Some(n);
        self
    }

    pub fn on_tap(mut self, m: M) -> Self {
        self.on_tap = Some(m);
        self
    }
    pub fn on_hold(mut self, m: M) -> Self {
        self.on_hold = Some(m);
        self
    }
    /// A long press: `m` once, when the finger has rested on the view, and nothing more from that finger (no tap when it
    /// lifts, no scrolling of what is behind).
    pub fn on_long(mut self, m: M) -> Self {
        self.on_long = Some(m);
        self
    }
    /// Puts the view, with all it holds, where the view marked as the thing `id` ([`View::morph`], [`View::unfold`]) is
    /// on screen: their top left corners meet, unless it would leave the view it is in, which it never does. With no
    /// such view in sight it stays where the layout has it.
    pub fn near(mut self, id: u64) -> Self {
        self.near = Some(id);
        self
    }
    /// Its card, and where a finger finds it, is the whole screen and not its own box: the veil behind a sheet that is
    /// shown inside a page. What it holds is laid out in its box.
    pub fn cover(mut self) -> Self {
        self.cover = true;
        self
    }
    /// Makes the view, with all it holds, follow the scrolling view beside it (the first one in the nearest view that
    /// holds both): see [`Fold`]. Nothing is laid out or painted again on the way.
    pub fn fold(mut self, f: Fold) -> Self {
        self.fold = Some(f);
        self
    }
    pub fn on_drag(mut self, f: impl Fn(Drag) -> M + 'static) -> Self {
        self.on_drag = Some(Rc::new(f));
        self
    }
    /// Like [`View::on_drag`], for a view in a list that scrolls up and down: a drag that starts more up or down
    /// than sideways is the list's.
    pub fn on_drag_across(self, f: impl Fn(Drag) -> M + 'static) -> Self {
        View { across: true, ..self.on_drag(f) }
    }
    /// Scrolls its children (they may be longer than it); a finger drags them, a flick glides them, the ends
    /// spring back. The position is kept by the toolkit, per view (key it if siblings come and go).
    pub fn scroll(mut self) -> Self {
        self.scroll = true;
        self
    }
}

/// A scrolling column of `count` rows, each `extent` units tall (its gap to the next included): only the rows near
/// what is shown are built, so its length doesn't matter. Each row is keyed by its index unless it has a key.
pub fn list<M>(count: usize, extent: f32, row: impl Fn(usize) -> View<M> + 'static) -> View<M> {
    let mut v = View::new(Axis::Column, vec![]).scroll();
    v.lazy = Some(Lazy { count, extent, row: Rc::new(row) });
    v
}

pub fn column<M>(children: Vec<View<M>>) -> View<M> {
    View::new(Axis::Column, children)
}

pub fn row<M>(children: Vec<View<M>>) -> View<M> {
    View::new(Axis::Row, children)
}

pub fn stack<M>(children: Vec<View<M>>) -> View<M> {
    View::new(Axis::Stack, children)
}

/// Empty room: `spacer().grow(1.0)` pushes its siblings apart.
pub fn spacer<M>() -> View<M> {
    View::new(Axis::Stack, vec![])
}

/// Text in `font` at `size` units; wraps to the width it is given.
pub fn text<M>(s: impl Into<String>, font: &FontRef, size: f32) -> View<M> {
    let mut v = View::new(Axis::Stack, vec![]);
    v.label = Some(Label {
        text: s.into(),
        font: font.clone(),
        size,
        color: [1.0; 4],
        align: Align::Start,
        weight: None,
        firm: 0.0,
    });
    v
}

impl<M> View<M> {
    /// Shows `p` (one pixel per pixel; the view's frame should be the pixels' size).
    pub fn pixels(mut self, p: render::Pixels) -> Self {
        self.pixels = Some(p);
        self
    }

    /// The text's colour (text views).
    pub fn color(mut self, c: [f32; 4]) -> Self {
        if let Some(l) = &mut self.label {
            l.color = c;
        }
        self
    }
    /// The text's weight on the font's own scale (400 regular, 600 semibold): a change moves there on a spring
    /// (living type, D127). A font that is not variable stays as it is.
    pub fn weight(mut self, w: f32) -> Self {
        if let Some(l) = &mut self.label {
            l.weight = Some(w);
        }
        self
    }
    /// The text firms up by `by` of weight while the control it is in is pressed (D127: a label firms up under
    /// the finger). For a label of one line with room: heavier text is a little wider.
    pub fn firm(mut self, by: f32) -> Self {
        if let Some(l) = &mut self.label {
            l.firm = by;
        }
        self
    }
    /// The text's alignment in its box (text views).
    pub fn align(mut self, a: Align) -> Self {
        if let Some(l) = &mut self.label {
            l.align = a;
        }
        self
    }
}

/// The fonts the system style's weights are drawn with (D110). Two weights ship: Regular and SemiBold.
#[derive(Clone)]
pub struct Fonts {
    pub regular: FontRef,
    pub semibold: FontRef,
}

impl Fonts {
    /// The font for a weight (100 to 900): SemiBold from 550 up.
    pub fn weight(&self, weight: u16) -> &FontRef {
        if weight >= 550 { &self.semibold } else { &self.regular }
    }
}

/// Text in a text style of the system style, in `color`. (The style's line height is not used yet: lines are
/// set at the font's own.)
pub fn styled<M>(s: impl Into<String>, fonts: &Fonts, t: style::TextStyle, color: [f32; 4]) -> View<M> {
    text(s, fonts.weight(t.weight), t.size).color(color)
}
