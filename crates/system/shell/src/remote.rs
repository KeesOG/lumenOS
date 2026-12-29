//! An app's UI as the shell keeps it (D49 (3)): the retained tree of nodes the app builds and edits over its
//! connection, checked against limits, and turned into toolkit views at each Commit. Everything here comes from
//! another process: foreign bytes (CLAUDE.md). A message that breaks a rule is a protocol error and ends the app.

use crate::typing::{Field, MAX_FIELD, Typing};
use appproto::Msg;
use std::collections::HashMap;
use std::rc::Rc;
use ui::{Align, Cross, Fonts, Main, Size, View, column, row, spacer, stack, text};

/// How far down from the top of its line a grip of marked words reaches (units).
const KNOB: f32 = 48.0;
/// Limits of one app's tree. This one: bytes of text in all its fields.
pub const MAX_HELD: usize = 1 << 20;
pub const MAX_NODES: usize = 4096;
pub const MAX_DEPTH: usize = 64;
pub const MAX_TEXT: usize = 4096;
/// Keys of an app's views: this bit, the app's tile and the node's id, apart from the shell's own keys and from
/// another open app's (the switcher shows several at once).
const KEY_BASE: u64 = 1 << 40;

/// The key of node `id` of the app of `tile`.
pub fn key(tile: usize, id: u32) -> u64 {
    KEY_BASE | (tile as u64) << 41 | u64::from(id)
}

/// The toolkit's name for an app's thing: apart from other apps' and from the home's own (those are small numbers).
fn thing(tile: usize, id: u64) -> u64 {
    (id ^ (tile as u64).wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15)) | 1 << 63
}

#[derive(Clone, Debug, Default)]
struct Node {
    /// The thing it stands for ([`thing`] names it).
    thing: Option<u64>,
    /// Placed where this thing is.
    near: Option<u64>,
    /// The tags of a long press and of a pull down.
    held: Option<u32>,
    pulled: Option<u32>,
    fold: Option<ui::Fold>,
    /// The page's own title.
    title: bool,
    /// It flows into nothing and nothing into it.
    apart: bool,
    parent: u32,
    depth: usize,
    children: Vec<u32>,
    axis: u8,
    cross: u8,
    main: u8,
    width: (u8, f32),
    height: (u8, f32),
    padding: [f32; 4],
    spacing: f32,
    scroll: bool,
    fill: Option<Fill>,
    label: Option<Label>,
    /// A text field: the words of its label are its own.
    field: Option<Field>,
    tap: Option<u32>,
    look: Option<(f32, f32)>,
    /// How changes of the node and its children move, if the app named a spring token.
    spring: Option<style::Motion>,
    /// Shows the app's own pixels (D65), this many each way; the node's box is that size.
    surface: Option<(u32, u32)>,
    /// The state the app says the node is in (K1 step 2): passed to the children, drawn by the system.
    disabled: bool,
    selected: bool,
}

/// What a node's parents pass down to it.
#[derive(Clone, Copy, Default)]
struct Passed {
    disabled: bool,
    selected: bool,
    /// On a card, not on the sky itself.
    carded: bool,
    /// That card is a solid one in the dark style's colours (the accent on the sky): so are the words on it.
    night: bool,
    /// On clear glass (the dark look's panes): the sky shows through, so the sky's ink reads best.
    clear: bool,
    /// Chosen, where a pane would be: the card is the accent itself.
    lit: bool,
    /// It scrolls.
    rolls: bool,
    /// On a glass bar: content of any colour passes behind it, so its words take the one ink that reads on it.
    bar: bool,
}

/// The solid colours that take the dark style's shade on the sky.
fn fill_on_sky(r: style::Role) -> bool {
    use style::Role;
    matches!(r, Role::Accent | Role::Positive | Role::Warning | Role::Danger)
}

/// The most glass panes of one app at a time: each has a backdrop of its own to blur. A card past these is a plain
/// card of the same tint.
pub const MAX_PANES: u32 = 10;

/// The most glass bars of one app: a top one, a bottom one, and one to spare. They count apart from the panes (a bar
/// comes last in the tree, after a page of cards). One past these is a plain card of the tint, nearly solid.
pub const MAX_BARS: u32 = 3;

/// How an app's node is dragged down (a sheet): what a finger on it sends the shell, and the one being dragged now with
/// how far down it is (units).
pub struct Pull<'a, M> {
    pub to: fn(u32, ui::Drag) -> M,
    pub now: Option<(u32, f32)>,
    /// The field being typed in, what a finger on a field sends, and one on an end of the marked words (the last?).
    pub typing: Option<&'a Typing>,
    pub text: fn(u32, usize, ui::Press) -> M,
    pub grip: fn(bool, usize) -> M,
}

/// What an app is drawn with (D121, D125): the user's style, and the same style in the dark for what lies on the
/// sky, which is dark in both looks. The app's page is the sky, and its cards on it are glass, with no word from the
/// app: it names the roles, as before.
pub struct Page<'a> {
    pub style: &'a style::Style,
    pub night: &'a style::Style,
    pub fonts: &'a Fonts,
    /// Cards are glass; else plain cards of the same tint (a window in motion under a finger, or in the switcher).
    pub glass: bool,
}

impl Page<'_> {
    /// A role's colour for words: on the sky itself the sky's ink.
    fn ink(&self, r: style::Role, at: Passed) -> style::Color {
        use style::Role;
        match r {
            _ if at.bar => self.style.color(Role::OnSurface),
            _ if at.night => self.night.color(r),
            _ if at.carded && !at.clear => self.style.color(r),
            Role::OnSurface => self.night.color(Role::OnGlass),
            Role::OnSurfaceDim | Role::OnSurfaceFaint => self.night.color(Role::OnGlassDim),
            r => self.night.color(r),
        }
    }

    /// A role's colour for a card on the sky that is not glass.
    fn night_fill(&self, r: style::Role) -> style::Color {
        use style::Role;
        match r {
            Role::Veil | Role::Press | Role::Glass | Role::GlassStrong => self.night.color(r),
            // A well in the sky, not a slab.
            Role::SurfaceSunken => self.style.color_at(r, 0.6),
            // The accent and the signals: the dark style's, which are light. The light look's are made for white
            // pages and drown in the sky.
            r if fill_on_sky(r) => self.night.color(r),
            r => self.style.color(r),
        }
    }

    /// The tint of a pane on the sky, as in Settings (D132): clear glass in the dark look (light ink), near-white
    /// frost in the light one (dark ink). `raised`: it stands out, a button.
    pub fn tint(style: &style::Style, night: &style::Style, raised: bool) -> style::Color {
        use style::Role;
        match (style.dark, raised) {
            (true, false) => night.color(Role::Glass),
            (true, true) => night.color(Role::GlassStrong),
            (false, false) => style.color_at(Role::Surface, 0.82),
            (false, true) => style.color_at(Role::SurfaceRaised, 0.82),
        }
    }
}

/// A card: raw values, and the style tokens that take their place where the app named one this system knows
/// (D110). A token is resolved when the tree becomes views, so a change of style restyles the app with no word to
/// it.
#[derive(Clone, Debug)]
struct Fill {
    color: u32,
    radius: f32,
    elevation: f32,
    role: Option<style::Role>,
    radius_role: Option<style::Radius>,
    elevation_role: Option<style::Elevation>,
}

#[derive(Clone, Debug)]
struct Label {
    text: String,
    size: f32,
    color: u32,
    align: u8,
    bold: bool,
    role: Option<style::Role>,
    style: Option<style::TextRole>,
}

impl Label {
    /// How a field's text looks that has no Label.
    fn plain() -> Label {
        Label {
            text: String::new(),
            size: 16.0,
            color: 0,
            align: 0,
            bold: false,
            role: Some(style::Role::OnSurface),
            style: Some(style::TextRole::Body),
        }
    }
}

/// A token from its wire number: 0 is "the raw value", n is token n - 1; a number past the tokens this system
/// knows (a newer app) is the raw value too.
fn token<T>(n: u8, from: fn(u8) -> Option<T>) -> Option<T> {
    n.checked_sub(1).and_then(from)
}

/// The tree as edited so far, and as last committed (what is shown).
pub struct Tree {
    nodes: HashMap<u32, Node>,
    shown: Rc<HashMap<u32, Node>>,
    pub commits: u32,
    /// Bytes of text in its fields.
    held: usize,
    /// Pixels per unit: a surface's box in units.
    pub unit: f32,
    /// The app's tile (for its views' keys).
    tile: usize,
}

/// Shown nodes, ready to become views, with the newest frame of each surface.
#[derive(Clone, Default)]
pub struct Shown {
    nodes: Rc<HashMap<u32, Node>>,
    /// Whether the app draws itself in full ([`Shown::custom`]), worked out at the commit.
    custom: bool,
    /// A glass bar is in it, worked out at the commit.
    barred: bool,
    /// The app shows the page's title itself.
    titled: bool,
    pub frames: HashMap<u32, render::Pixels>,
    unit: f32,
    tile: usize,
}

impl Shown {
    /// The app's tile has another place now.
    pub fn moved(&mut self, tile: usize) {
        self.tile = tile;
    }
}

/// Units, kept to what a screen can hold (NaN and infinities are 0).
fn units(v: f32, max: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, max) } else { 0.0 }
}

fn rgba(c: u32) -> [f32; 4] {
    [
        (c >> 24) as f32 / 255.0,
        (c >> 16 & 0xff) as f32 / 255.0,
        (c >> 8 & 0xff) as f32 / 255.0,
        (c & 0xff) as f32 / 255.0,
    ]
}

impl Default for Tree {
    fn default() -> Self {
        let mut nodes = HashMap::new();
        nodes.insert(0, Node { cross: 3, ..Default::default() });
        Tree { shown: Rc::new(nodes.clone()), nodes, commits: 0, unit: 1.0, tile: 0, held: 0 }
    }
}

/// Pixels a surface may have each way, and in all (a 4K frame: 32 MiB per buffer).
pub const MAX_SIDE: u32 = 4096;
pub const MAX_PIXELS: u64 = 8_388_608;

/// Checks a Surface request's size: `None` for 0 x 0 (no surface).
pub fn size(width: u32, height: u32) -> Result<Option<(u32, u32)>, String> {
    match (width, height) {
        (0, 0) => Ok(None),
        (w, h)
            if (1..=MAX_SIDE).contains(&w)
                && (1..=MAX_SIDE).contains(&h)
                && u64::from(w) * u64::from(h) <= MAX_PIXELS =>
        {
            Ok(Some((w, h)))
        }
        (w, h) => Err(format!("surface {w} x {h} is out of range")),
    }
}

impl Tree {
    fn node(&mut self, id: u32) -> Result<&mut Node, String> {
        self.nodes.get_mut(&id).ok_or_else(|| format!("no node {id}"))
    }

    /// Applies one message from the app. `Ok(true)`: a Commit (show the tree).
    pub fn apply(&mut self, m: Msg) -> Result<bool, String> {
        match m {
            Msg::Hello(_) => return Err("hello twice".into()),
            Msg::Node(n) => {
                if n.id == 0 || self.nodes.contains_key(&n.id) {
                    return Err(format!("node id {} is 0 or in use", n.id));
                }
                if self.nodes.len() >= MAX_NODES {
                    return Err(format!("more than {MAX_NODES} nodes"));
                }
                let p = self.node(n.parent)?;
                let depth = p.depth.saturating_add(1);
                if depth > MAX_DEPTH {
                    return Err(format!("deeper than {MAX_DEPTH}"));
                }
                let at = (n.index as usize).min(p.children.len());
                p.children.insert(at, n.id);
                self.nodes.insert(n.id, Node { parent: n.parent, depth, ..Default::default() });
            }
            Msg::Remove(r) => {
                if r.id == 0 {
                    return Err("the root cannot go".into());
                }
                let parent = self.node(r.id)?.parent;
                self.node(parent)?.children.retain(|&c| c != r.id);
                let mut gone = vec![r.id];
                while let Some(id) = gone.pop() {
                    if let Some(n) = self.nodes.remove(&id) {
                        self.held = self.held.saturating_sub(n.field.map_or(0, |f| f.text.len()));
                        gone.extend(n.children);
                    }
                }
            }
            Msg::Move(m) => {
                if m.id == 0 {
                    return Err("the root cannot move".into());
                }
                let parent = self.node(m.id)?.parent;
                let c = &mut self.node(parent)?.children;
                c.retain(|&c| c != m.id);
                c.insert((m.index as usize).min(c.len()), m.id);
            }
            Msg::Layout(l) => {
                let n = self.node(l.id)?;
                if l.axis > 2 || l.cross > 3 || l.main > 3 || l.width_kind > 2 || l.height_kind > 2 {
                    return Err("layout value out of range".into());
                }
                let p = match l.padding.as_slice() {
                    [] => [0.0; 4],
                    [a] => [*a; 4],
                    [a, b, c, d] => [*a, *b, *c, *d],
                    _ => return Err("padding takes 0, 1 or 4 values".into()),
                };
                (n.axis, n.cross, n.main) = (l.axis, l.cross, l.main);
                n.width = (l.width_kind, units(l.width, 10_000.0));
                n.height = (l.height_kind, units(l.height, 10_000.0));
                n.padding = p.map(|v| units(v, 1000.0));
                n.spacing = units(l.spacing, 1000.0);
                n.scroll = l.scroll;
            }
            Msg::Fill(f) => {
                self.node(f.id)?.fill = Some(Fill {
                    color: f.color,
                    radius: units(f.radius, 1000.0),
                    elevation: units(f.elevation, 64.0),
                    role: token(f.role, style::Role::from_u8),
                    radius_role: token(f.radius_role, style::Radius::from_u8),
                    elevation_role: token(f.elevation_role, style::Elevation::from_u8),
                });
            }
            Msg::Field(f) => {
                if f.text.len() > MAX_FIELD || f.hint.len() > MAX_TEXT {
                    return Err(format!("a field's text longer than {MAX_FIELD} bytes"));
                }
                let new = Field {
                    text: f.text,
                    hint: f.hint,
                    many: f.many,
                    enter: f.enter,
                    limit: if f.limit == 0 { MAX_FIELD } else { (f.limit as usize).min(MAX_FIELD) },
                    focus: f.focus,
                    secret: f.secret,
                    digits: f.digits,
                    seq: f.seen,
                };
                let n = self.node(f.id)?;
                let old = n.field.take().unwrap_or_default();
                // An answer to a text that was typed on since: what was typed stays.
                let late = f.seen != old.seq;
                let new = if late { Field { text: old.text.clone(), seq: old.seq, ..new } } else { new };
                let held = (new.text.len(), old.text.len());
                n.field = Some(new);
                self.held = self.held.saturating_add(held.0).saturating_sub(held.1);
                if self.held > MAX_HELD {
                    return Err(format!("more than {MAX_HELD} bytes in its fields"));
                }
            }
            Msg::Label(l) => {
                if l.text.len() > MAX_TEXT {
                    return Err(format!("text longer than {MAX_TEXT} bytes"));
                }
                if l.align > 2 || l.weight > 1 {
                    return Err("label value out of range".into());
                }
                let size = units(l.size, 200.0).max(1.0);
                self.node(l.id)?.label = Some(Label {
                    text: l.text,
                    size,
                    color: l.color,
                    align: l.align,
                    bold: l.weight == 1,
                    role: token(l.role, style::Role::from_u8),
                    style: token(l.style, style::TextRole::from_u8),
                });
            }
            Msg::Tap(t) => self.node(t.id)?.tap = (t.tag != 0).then_some(t.tag),
            Msg::Look(l) => {
                let n = self.node(l.id)?;
                n.look = Some((units(l.opacity, 1.0), units(l.scale, 4.0)));
                n.spring = token(l.spring, style::Motion::from_u8);
            }
            Msg::Reach(r) => {
                let n = self.node(r.id)?;
                (n.held, n.pulled) = ((r.held != 0).then_some(r.held), (r.pulled != 0).then_some(r.pulled));
            }
            Msg::Near(m) => self.node(m.id)?.near = (m.thing != 0).then_some(m.thing),
            Msg::Fold(f) => {
                let far = |v: f32| if v.is_finite() { v.clamp(-1000.0, 1000.0) } else { 0.0 };
                let fold = ui::Fold {
                    by: units(f.by, 1000.0),
                    to: [far(f.dx), far(f.dy)],
                    scale: units(f.scale, 4.0),
                    fade: units(f.fade, 1000.0),
                    opacity: [units(f.from, 1.0), units(f.to, 1.0)],
                };
                self.node(f.id)?.fold = (fold.by > 0.0).then_some(fold);
            }
            Msg::Title(t) => self.node(t.id)?.title = t.on,
            Msg::Apart(m) => self.node(m.id)?.apart = m.on,
            Msg::Morph(m) => self.node(m.id)?.thing = (m.thing != 0).then_some(m.thing),
            Msg::State(st) => {
                let n = self.node(st.id)?;
                (n.disabled, n.selected) = (st.disabled, st.selected);
            }
            Msg::Surface(f) => self.node(f.id)?.surface = size(f.width, f.height)?,
            Msg::Commit(_) => {
                self.shown = Rc::new(self.nodes.clone());
                self.commits = self.commits.wrapping_add(1);
                return Ok(true);
            }
            m => return Err(format!("message {} is not for the system", m.id())),
        }
        Ok(false)
    }

    /// An empty tree for a screen of `unit` pixels per unit.
    pub fn new(unit: f32, tile: usize) -> Tree {
        Tree { unit, tile, ..Tree::default() }
    }

    /// The app's tile has another place now.
    pub fn moved(&mut self, tile: usize) {
        self.tile = tile;
    }

    pub fn shown(&self) -> Shown {
        let all = || self.shown.values();
        let cards = all().any(|n| n.fill.as_ref().is_some_and(|f| f.role.is_some()));
        let words = all().any(|n| n.field.is_some() || n.label.as_ref().is_some_and(|l| l.role.is_some()));
        let pixels = all().any(|n| n.surface.is_some());
        // (Nothing committed yet: only the root.)
        let custom = self.shown.len() > 1 && !cards && (pixels || !words);
        // (A sheet or a menu over the page is no bar of the page: its cards stay glass when one opens.)
        let barred = self.shown.values().any(|n| {
            n.fill.as_ref().is_some_and(|f| f.role == Some(style::Role::Bar)) && n.pulled.is_none() && !self.placed(n)
        });
        let titled = all().any(|n| n.title);
        Shown {
            nodes: self.shown.clone(),
            custom,
            barred,
            titled,
            frames: HashMap::new(),
            unit: self.unit,
            tile: self.tile,
        }
    }

    /// Whether a shown node or one it is in is placed near a thing (part of a menu).
    fn placed(&self, n: &Node) -> bool {
        // (Bounded: a tree is at most MAX_DEPTH deep.)
        let up = std::iter::successors(Some(n), |n| (n.depth > 0).then(|| self.shown.get(&n.parent)).flatten());
        up.take(MAX_DEPTH + 1).any(|n| n.near.is_some())
    }

    /// The owner typed this in the field `id` (the app is told it with `seq`).
    pub fn typed(&mut self, id: u32, text: &str, seq: u32) {
        if let Some(f) = self.nodes.get_mut(&id).and_then(|n| n.field.as_mut()) {
            self.held = self.held.saturating_add(text.len()).saturating_sub(f.text.len());
            (f.text, f.seq) = (text.to_string(), seq);
        }
    }

    /// Whether node `id` exists (as edited so far).
    pub fn has(&self, id: u32) -> bool {
        self.nodes.contains_key(&id)
    }
}

impl Shown {
    /// Whether `other` shows the same commit and the same frames.
    pub fn same(&self, other: &Shown) -> bool {
        Rc::ptr_eq(&self.nodes, &other.nodes) && self.frames == other.frames
    }

    /// The text field `id`, if it is one.
    pub fn field(&self, id: u32) -> Option<&Field> {
        self.nodes.get(&id)?.field.as_ref()
    }

    /// The field that asks for the keyboard now and did not `before`; and whether one that did does no more.
    pub fn focus(&self, before: Option<&Shown>) -> (Option<u32>, bool) {
        let wants = |s: &Shown, id: &u32| s.field(*id).is_some_and(|f| f.focus);
        let new = self.nodes.keys().find(|id| wants(self, id) && !before.is_some_and(|b| wants(b, id)));
        let gone = before.is_some_and(|b| b.nodes.keys().any(|id| wants(b, id) && !wants(self, id)));
        (new.copied(), gone)
    }

    /// The owner typed this in the field `id`: shown until the app's next screen.
    pub fn typed(&mut self, id: u32, text: &str, seq: u32) {
        if self.field(id).is_some_and(|f| f.seq != seq || f.text != text)
            && let Some(f) = Rc::make_mut(&mut self.nodes).get_mut(&id).and_then(|n| n.field.as_mut())
        {
            (f.text, f.seq) = (text.to_string(), seq);
        }
    }

    /// The app draws itself: it has none of the system's cards, and shows pixels of its own or names no colour of
    /// the system's at all. It keeps its look as it is: a plain page under it, no sky, no glass.
    pub fn custom(&self) -> bool {
        self.custom
    }

    /// The app shows the page's title itself.
    pub fn titled(&self) -> bool {
        self.titled
    }

    /// The committed tree as views in the look `lk`: tokens the app named become its style's values. A tap on a
    /// node with a tag sends `tap(tag)`.
    pub fn view<M: Clone + 'static>(&self, lk: &Page, tap: &impl Fn(u32) -> M) -> View<M> {
        self.view_pulled(lk, tap, None)
    }

    /// [`Shown::view`] with sheets a finger can pull down.
    pub fn view_pulled<M: Clone + 'static>(
        &self,
        lk: &Page,
        tap: &impl Fn(u32) -> M,
        pull: Option<Pull<'_, M>>,
    ) -> View<M> {
        self.build(0, Passed { carded: self.custom, ..Default::default() }, lk, &mut (0, 0), (tap, pull.as_ref()))
    }

    /// The cursor of the field typed in, or the marked words with a grip at each end: what of it stands in the part of
    /// the text drawn from byte `start` to `end`, the `last` one or not.
    fn cursor<M: Clone + 'static>(
        &self,
        t: &Typing,
        ink: style::Color,
        grip: fn(bool, usize) -> M,
        (start, end, last): (usize, usize, bool),
    ) -> Vec<View<M>> {
        // (Where two parts meet is the start of the second.)
        let here = |at: usize| at.checked_sub(start).filter(|_| at < end || last && at == end);
        // (Keys no node has: nodes are 32 bits.)
        let key = |n: u64| key(self.tile, 0) | n << 33;
        let at = t.drawn(t.cursor);
        // (Still, as everything on a screen nobody touches.)
        let bar = |at: usize| row(vec![]).width(Size::Fixed(2.0)).fill(ink, 1.0, 0.0).at_char(at);
        let Some((from, to)) = t.marked().map(|(a, b)| (t.drawn(a), t.drawn(b))) else {
            return here(at).map(|at| bar(at).show(t.stands()).key(key(1)).apart()).into_iter().collect();
        };
        let mark = style::color::alpha(ink, 0.3);
        let mut v = vec![];
        if from < end && to > start {
            let (a, b) = (from.max(start) - start, to.min(end) - start);
            let piece = |i| row(vec![]).fill(mark, 2.0, 0.0).over_chars(a, b, i).key(key(2 + u64::from(i))).apart();
            v.extend((0..3).map(piece));
        }
        for (last, at) in [(false, from), (true, to)] {
            let Some(at) = here(at) else { continue };
            // The knob hangs under the line; the finger has more room than the eye.
            let knob = column(vec![spacer().grow(1.0), row(vec![]).size(18.0, 18.0).fill(ink, 9.0, 0.0)])
                .cross(ui::Cross::Center)
                .size(style::TOUCH_MIN, KNOB)
                .on_grip(move |b| grip(last, b))
                .key(1);
            let hold = stack(vec![knob])
                .width(Size::Fixed(style::TOUCH_MIN))
                .at_char(at)
                .key(key(5 + u64::from(last)))
                .apart();
            v.push(bar(at).show(at as u64).key(key(7 + u64::from(last))).apart());
            v.push(hold);
        }
        v
    }

    fn build<M: Clone + 'static>(
        &self,
        id: u32,
        from: Passed,
        lk: &Page,
        panes: &mut (u32, u32),
        acts: (&impl Fn(u32) -> M, Option<&Pull<'_, M>>),
    ) -> View<M> {
        use style::Role;
        let Some(n) = self.nodes.get(&id) else { return stack(vec![]) };
        let st = lk.style;
        // A card on the sky is a pane of glass: a role's, or one of the app's own colour stays as it is.
        let role = n.fill.as_ref().and_then(|f| f.role);
        let surface = matches!(role, Some(Role::Surface | Role::SurfaceRaised)) && !n.selected;
        let pane = surface && !from.carded;
        let bar = role == Some(Role::Bar) && !n.selected;
        // What scrolls under a bar is a plain card of the tint: panes made anew in every frame, and a bar made anew
        // over them, are glass twice, more than a cheap phone draws in a frame (measured: V1.md, step 5 part 3).
        let still = !(from.rolls && self.barred);
        let glass = lk.glass && (pane && still && panes.0 < MAX_PANES || bar && panes.1 < MAX_BARS);
        *panes = (panes.0 + u32::from(glass && pane), panes.1 + u32::from(glass && bar));
        // A raw colour that lets more than half of the sky through is no ground for dark words.
        let ground = n.fill.as_ref().is_some_and(|f| match f.role {
            Some(r) => !matches!(r, Role::Veil | Role::Glass | Role::GlassStrong | Role::Press),
            None => f.color & 0xff >= 0x80,
        });
        // Disabled is drawn once, at the node that says it (its opacity covers the children).
        // Chosen among panes, the soft accent would be a dark hole in the dark look and one more pale pane in the
        // light one.
        let on_glass = matches!(role, Some(Role::Surface | Role::SurfaceRaised)) && !from.carded;
        let lit = n.selected && on_glass;
        let here = Passed {
            disabled: from.disabled || n.disabled,
            selected: from.selected || n.selected,
            carded: from.carded || n.selected && n.fill.is_some() || ground,
            night: match role {
                Some(r) if !from.carded && !n.selected => fill_on_sky(r),
                _ => from.night && !ground,
            },
            clear: if pane { st.dark } else { from.clear && !ground && !n.selected },
            lit: lit || from.lit && !ground,
            rolls: from.rolls || n.scroll,
            bar: bar || from.bar && !ground,
        };
        // Depth is bounded by MAX_DEPTH, so this recursion is too.
        // What is not to be seen (a list under the page it opened) takes no glass from what is.
        let mut unseen = (0, 0);
        let panes = if n.look.is_some_and(|l| l.0 <= 0.0) { &mut unseen } else { panes };
        let kids = n.children.iter().map(|&c| self.build(c, here, lk, panes, acts)).collect();
        let (tap, pull) = acts;
        let plain = n.field.as_ref().filter(|_| n.label.is_none()).map(|_| Label::plain());
        let mut v = match n.axis {
            1 => row(kids),
            2 => stack(kids),
            _ => column(kids),
        };
        if let Some(l) = n.label.as_ref().or(plain.as_ref()) {
            let a = [Align::Start, Align::Center, Align::End][usize::from(l.align).min(2)];
            let (size, weight) = match l.style {
                Some(t) => (st.text(t).size, st.text(t).weight),
                None => (l.size, if l.bold { 600 } else { 400 }),
            };
            // On a selected card, text in a surface colour (or a raw one) takes the soft accent's ink; a role
            // that means something of its own (danger, the accent) stays.
            let surface_ink =
                matches!(l.role, None | Some(Role::OnSurface | Role::OnSurfaceDim | Role::OnSurfaceFaint));
            let color = match l.role {
                _ if here.lit && surface_ink => lk.night.color(Role::OnAccent),
                _ if here.selected && surface_ink => st.color(Role::OnAccentSoft),
                Some(r) => lk.ink(r, here),
                None => rgba(l.color),
            };
            let typing = pull.and_then(|p| Some((p.typing.filter(|t| t.id == Some(id))?, p.grip)));
            let field = typing.map(|t| &t.0.field).or(n.field.as_ref());
            let (words, color) = match field {
                Some(f) if f.text.is_empty() => {
                    // (On a bar all words take one ink: a hint is fainter there too, or it reads as typed.)
                    let ink = lk.ink(Role::OnSurfaceDim, here);
                    (f.hint.clone(), if here.bar { style::color::alpha(ink, 0.55) } else { ink })
                }
                Some(f) => (Typing::shown(f), color),
                None => (l.text.clone(), color),
            };
            let line = |words: String| text(words, lk.fonts.weight(weight), size).color(color).align(a);
            let cursor = |part| typing.map(|(t, grip)| self.cursor(t, lk.ink(Role::Accent, here), grip, part));
            if field.is_some_and(|f| f.many && !f.text.is_empty()) {
                // A long text is drawn in parts: a key lays out and paints one.
                let parts = parts(&words);
                let all = parts.len();
                let part = |(n, (from, to)): (usize, (usize, usize))| {
                    let last = n + 1 == all;
                    let mine = words.get(from..to).unwrap_or_default();
                    // (The next part is on a line of its own as it is.)
                    let mut t = line(mine.strip_suffix('\n').filter(|_| !last).unwrap_or(mine).to_string());
                    t.children = cursor((from, to, last)).unwrap_or_default();
                    // The lines after one that wraps are where they belong at once, as in one text.
                    t.part(from).spring(ui::Spring::NONE).key(n as u64).apart()
                };
                let kids = v.children;
                v = column(parts.into_iter().enumerate().map(part).collect());
                v.children.extend(kids);
            } else {
                let end = words.len();
                let mut t = line(words);
                t.children = v.children;
                t.children.extend(cursor((0, end, true)).unwrap_or_default());
                v = t;
            }
        }
        let size = |(k, x): (u8, f32)| match k {
            1 => Size::Fixed(x),
            2 => Size::Grow(x),
            _ => Size::Auto,
        };
        v = v
            .cross([Cross::Start, Cross::Center, Cross::End, Cross::Stretch][usize::from(n.cross).min(3)])
            .main([Main::Start, Main::Center, Main::End, Main::Between][usize::from(n.main).min(3)])
            .width(size(n.width))
            .height(size(n.height))
            .padding_each(n.padding[0], n.padding[1], n.padding[2], n.padding[3])
            .spacing(n.spacing)
            .key(key(self.tile, id));
        if n.scroll {
            v = v.scroll();
        }
        if let Some((w, h)) = n.surface {
            let u = if self.unit > 0.0 { self.unit } else { 1.0 };
            v = v.width(Size::Fixed(w as f32 / u)).height(Size::Fixed(h as f32 / u));
            if let Some(p) = self.frames.get(&id) {
                v = v.pixels(p.clone());
            }
        }
        if let Some(f) = &n.fill {
            let radius = f.radius_role.map_or(f.radius, |r| st.radius(r));
            let lift = f.elevation_role.map_or(f.elevation, |e| st.elevation(e));
            let tint = Page::tint(st, lk.night, lift > 0.0 || role == Some(Role::SurfaceRaised));
            let color = match f.role {
                _ if lit => lk.night.color(Role::Accent),
                _ if n.selected => st.color(Role::AccentSoft),
                _ if pane => tint,
                Some(Role::Bar) if glass => st.color(Role::Bar),
                // Not blurred, what is behind would mix with its words.
                Some(Role::Bar) => style::color::alpha(st.color(Role::Bar), 0.94),
                // A card on a card: a faint pane, not glass seen through glass.
                Some(Role::Surface) => st.color(Role::Veil),
                Some(r) if !from.carded => lk.night_fill(r),
                Some(r) => st.color(r),
                None => rgba(f.color),
            };
            v = match glass {
                true => v.glass(color, radius, style::GLASS[0], style::GLASS[1]),
                // Glass throws no shadow, and neither does what stands in for it.
                false => v.fill(color, radius, if surface || bar { 0.0 } else { lift }),
            };
            if role == Some(Role::Scrim) {
                // The veil behind a sheet: over the whole screen, not only the app's part of it.
                v = v.wash(st.color(Role::Scrim)).cover();
            }
            if bar {
                // A finger on a bar is not on what passes under it.
                v = v.solid();
            }
        }
        if let Some(t) = n.thing {
            v = v.unfold(thing(self.tile, t));
        }
        if let Some(t) = n.near {
            v = v.near(thing(self.tile, t));
        }
        if let Some(f) = n.fold {
            v = v.fold(f);
        }
        if n.apart {
            v = v.apart();
        }
        if let Some(m) = n.spring {
            v = v.spring(st.spring(m).into());
        }
        let (o, s) = n.look.unwrap_or((1.0, 1.0));
        let o = if n.disabled && !from.disabled { o * style::DISABLED } else { o };
        if n.look.is_some() || o != 1.0 {
            v = v.opacity(o).scale(s);
        }
        if let Some(t) = n.tap {
            v = v.on_tap(tap(t));
        }
        if let Some(&Pull { text, .. }) = pull.filter(|_| n.field.is_some()) {
            v = v.on_text(move |at, how| text(id, at, how));
        }
        if let Some(t) = n.held {
            v = v.on_long(tap(t));
        }
        if let (Some(t), Some(&Pull { to, now, .. })) = (n.pulled, pull) {
            // (Solid: a finger on it is on it alone, and it stays under the status bar while it is dragged.)
            v = v.on_drag(move |d| to(t, d)).solid();
            if let Some((_, down)) = now.filter(|p| p.0 == t) {
                v = v.offset(0.0, down);
            }
        }
        // Disabled: the toolkit lets no tap reach the node or anything under it, whatever the app asked, and
        // none falls through to what is behind (the window's "tap to go back").
        v = v.disabled(n.disabled);
        v
    }
}

/// Bytes of a part of a long text: from the first on it may end where a paragraph does, at the second it does.
const PART: (usize, usize) = (256, 1024);

/// A long text cut between paragraphs. Whether it is cut after one depends on that paragraph, so that a change in the
/// text moves the cuts near it and no others.
fn parts(s: &str) -> Vec<(usize, usize)> {
    let (mut all, mut from, mut line) = (vec![], 0, 0);
    for (at, _) in s.match_indices('\n') {
        let (end, words) = (at + 1, s.get(line..at).unwrap_or_default());
        line = end;
        let sum = words.bytes().fold(0u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
        let long = end - from;
        // (Nothing after it: its last, empty line is its own.)
        if end < s.len() && (long >= PART.1 || long >= PART.0 && sum % 4 == 0) {
            all.push((from, end));
            from = end;
        }
    }
    all.push((from, s.len()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use appproto::{Commit, Label, Layout, Node as N, Remove, Tap};

    fn fonts() -> Fonts {
        let f = || {
            ui::FontRef::new(
                text::Font::new(include_bytes!("../../../../data/fonts/inter/Inter-Regular.ttf").to_vec()).unwrap(),
            )
        };
        Fonts { regular: f(), semibold: f() }
    }

    fn look<'a>(style: &'a style::Style, night: &'a style::Style) -> Page<'a> {
        // (Leaked: a test's fonts.)
        Page { style, night, fonts: Box::leak(Box::new(fonts())), glass: true }
    }

    /// A sheet's veil covers the screen, its card follows the finger, and a page's cards stay glass when one opens.
    #[test]
    fn a_sheet_follows_the_finger_and_leaves_the_page_as_it_is() {
        use appproto::{Fill as F, Fold, Near, Reach, Title};
        use style::{Choices, Role, Theme};
        let mut t = Tree::default();
        for (id, r) in [(1, Role::Surface), (2, Role::Scrim), (3, Role::Bar), (4, Role::Bar)] {
            t.apply(node(id, 0)).unwrap();
            t.apply(Msg::Fill(F { id, role: r as u8 + 1, ..Default::default() })).unwrap();
        }
        t.apply(Msg::Reach(Reach { id: 3, held: 0, pulled: 77 })).unwrap();
        t.apply(Msg::Near(Near { id: 4, thing: 5 })).unwrap();
        t.apply(Msg::Fold(Fold { id: 1, by: f32::NAN, dx: f32::INFINITY, ..Default::default() })).unwrap();
        t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();
        assert!(!t.shown().barred && !t.shown().titled());
        let st = Theme::default().resolve(&Choices::default(), None);
        let pull = Pull { to: |t, _| t, now: Some((77, 30.0)), typing: None, text: |t, _, _| t, grip: |_, _| 0 };
        let v = t.shown().view_pulled(&look(&st, &st), &|t| t, Some(pull));
        let [page, veil, sheet, menu] = &v.children[..] else { panic!() };
        assert!(page.fold.is_none() && page.fill.unwrap().glass.is_some());
        assert!(veil.cover && veil.fill.unwrap().wash);
        assert!(sheet.on_drag.is_some() && sheet.solid && sheet.offset == [0.0, 30.0]);
        assert_eq!(menu.near, Some(thing(0, 5)));
        t.apply(Msg::Title(Title { id: 1, on: true })).unwrap();
        t.apply(Msg::Apart(appproto::Apart { id: 1, on: true })).unwrap();
        assert!(t.apply(Msg::Apart(appproto::Apart { id: 9, on: true })).is_err(), "no node 9");
        t.apply(Msg::Commit(Commit { frame: 2 })).unwrap();
        assert!(t.shown().titled());
    }

    /// An app that names tokens is drawn in whatever style the user has, and again in another with no word
    /// from the app; raw values stay as sent; a token number of a newer system falls back to the raw value.
    #[test]
    fn tokens_follow_the_style_and_raw_values_stay() {
        use appproto::{Fill as F, Look};
        use style::{Choices, Elevation, Motion, Radius, Role, TextRole, Theme};
        let mut t = Tree::default();
        for id in 1..=4 {
            t.apply(node(id, 0)).unwrap();
        }
        let role = |r: Role| r as u8 + 1;
        t.apply(Msg::Fill(F {
            id: 1,
            color: 0x11223344,
            radius: 3.0,
            elevation: 1.0,
            role: role(Role::Surface),
            radius_role: Radius::L as u8 + 1,
            elevation_role: Elevation::High as u8 + 1,
        }))
        .unwrap();
        let label = Label { id: 1, text: "hi".into(), size: 40.0, color: 0xff0000ff, ..Default::default() };
        t.apply(Msg::Label(Label { role: role(Role::OnSurface), style: TextRole::Body as u8 + 1, ..label.clone() }))
            .unwrap();
        t.apply(Msg::Look(Look { id: 1, opacity: 1.0, scale: 1.0, spring: Motion::EffectsFast as u8 + 1 })).unwrap();
        // Raw.
        t.apply(Msg::Fill(F { id: 2, color: 0x11223344, radius: 3.0, elevation: 1.0, ..Default::default() })).unwrap();
        t.apply(Msg::Label(Label { id: 2, ..label.clone() })).unwrap();
        // Token numbers this system does not have: the raw values beside them.
        t.apply(Msg::Fill(F {
            id: 3,
            color: 0x11223344,
            radius: 3.0,
            elevation: 1.0,
            role: 250,
            radius_role: 250,
            elevation_role: 250,
        }))
        .unwrap();
        t.apply(Msg::Label(Label { id: 3, role: 250, style: 250, ..label })).unwrap();
        t.apply(Msg::Look(Look { id: 3, opacity: 1.0, scale: 1.0, spring: 250 })).unwrap();
        t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();

        let theme = Theme::default();
        let dark = theme.resolve(&Choices::default(), None);
        let light = theme.resolve(&Choices { dark: false, text_scale: 1.5, ..Choices::default() }, None);
        let shown = t.shown();
        for st in [&dark, &light] {
            let v = shown.view(&look(st, &dark), &|t| t);
            let (a, b, c) = (&v.children[0], &v.children[1], &v.children[2]);
            let f = a.fill.unwrap();
            // On the sky (D121): glass, standing out as it asked to be lifted.
            assert_eq!(f.color, Page::tint(st, &dark, true));
            assert_eq!((f.radius, f.glass), (st.radius(Radius::L), Some(style::GLASS)));
            let l = a.label.as_ref().unwrap();
            let ink = if st.dark { Role::OnGlass } else { Role::OnSurface };
            assert_eq!((l.color, l.size), (st.color(ink), st.text(TextRole::Body).size));
            assert_eq!(a.spring, Some(st.spring(Motion::EffectsFast).into()));
            for raw in [b, c] {
                let f = raw.fill.unwrap();
                assert_eq!((f.color, f.radius, f.elevation), (rgba(0x11223344), 3.0, 1.0));
                let l = raw.label.as_ref().unwrap();
                assert_eq!((l.color, l.size), ([1.0, 0.0, 0.0, 1.0], 40.0));
                assert_eq!(raw.spring, None);
            }
        }
        assert_ne!(dark.color(Role::Surface), light.color(Role::Surface));
        assert_eq!(light.text(TextRole::Body).size, 22.5);
    }

    /// An app that only names roles (D121, D125): its cards on the sky are glass, words on the sky take the sky's
    /// ink and words on a card the style's, in both looks; a card on a card is a faint pane; a list of cards gets no
    /// more panes than the GPU can carry; in motion there is no glass at all, and no colour changes.
    #[test]
    fn cards_on_the_sky_are_glass_and_words_keep_an_ink_that_reads() {
        use appproto::Fill as F;
        use style::{Choices, Role, Theme};
        let mut t = Tree::default();
        let fill = |id, r: Role| Msg::Fill(F { id, role: r as u8 + 1, ..Default::default() });
        let label = |id| {
            let l = Label { id, text: "x".into(), size: 10.0, role: Role::OnSurface as u8 + 1, ..Default::default() };
            Msg::Label(l)
        };
        // 1: words on the sky. 2: a card with words (3) and a card (4) in it. 5: a card in the accent, words in it (6).
        for m in [node(1, 0), node(2, 0), node(3, 2), node(4, 2), node(5, 0), node(6, 5)] {
            t.apply(m).unwrap();
        }
        for m in [label(1), label(3), label(6), fill(2, Role::Surface), fill(4, Role::Surface), fill(5, Role::Accent)] {
            t.apply(m).unwrap();
        }
        for id in 10..40 {
            t.apply(node(id, 0)).unwrap();
            t.apply(fill(id, Role::Surface)).unwrap();
        }
        t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();
        let dark = Theme::default().resolve(&Choices::default(), None);
        let light = Theme::default().resolve(&Choices { dark: false, ..Choices::default() }, None);
        for st in [&dark, &light] {
            let v = t.shown().view(&look(st, &dark), &|t| t);
            let ink = |v: &View<u32>| v.label.as_ref().unwrap().color;
            assert_eq!(ink(&v.children[0]), dark.color(Role::OnGlass));
            let card = &v.children[1];
            assert_eq!(ink(&card.children[0]), st.color(if st.dark { Role::OnGlass } else { Role::OnSurface }));
            let inner = card.children[1].fill.unwrap();
            assert_eq!((inner.color, inner.glass), (st.color(Role::Veil), None));
            // The accent on the sky is the dark style's in both looks, and so are the words on it.
            assert_eq!(v.children[2].fill.unwrap().color, dark.color(Role::Accent));
            assert_eq!(ink(&v.children[2].children[0]), dark.color(Role::OnSurface));
            let panes = |v: &View<u32>| v.children.iter().filter(|c| c.fill.is_some_and(|f| f.glass.is_some())).count();
            assert_eq!(panes(&v), MAX_PANES as usize);
            let still = t.shown().view(&Page { glass: false, ..look(st, &dark) }, &|t| t);
            assert_eq!(panes(&still), 0);
            assert!(!t.shown().custom());
            for (a, b) in v.children.iter().zip(&still.children) {
                assert_eq!(a.fill.map(|f| (f.color, f.radius)), b.fill.map(|f| (f.color, f.radius)));
            }
        }
    }

    /// A bar is glass wherever it is, after any number of cards; its words take the ink that reads over anything, but
    /// a button on it keeps its own; no finger goes through it; in motion it is nearly solid.
    #[test]
    fn a_bar_is_glass_over_the_content_and_holds_the_finger() {
        use appproto::Fill as F;
        use style::{Choices, Role, Theme};
        let mut t = Tree::default();
        let fill = |id, r: Role| Msg::Fill(F { id, role: r as u8 + 1, ..Default::default() });
        for id in 10..40 {
            t.apply(node(id, 0)).unwrap();
            t.apply(fill(id, Role::Surface)).unwrap();
        }
        for m in [node(1, 0), node(2, 1), node(3, 1), node(4, 3), fill(1, Role::Bar), fill(3, Role::Accent)] {
            t.apply(m).unwrap();
        }
        for (id, role) in [(2, Role::OnSurfaceDim), (4, Role::OnAccent)] {
            let l = Label { id, text: "x".into(), size: 10.0, role: role as u8 + 1, ..Default::default() };
            t.apply(Msg::Label(l)).unwrap();
        }
        t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();
        let dark = Theme::default().resolve(&Choices::default(), None);
        let light = Theme::default().resolve(&Choices { dark: false, ..Choices::default() }, None);
        for st in [&dark, &light] {
            let v = t.shown().view(&look(st, &dark), &|t| t);
            let bar = v.children.last().unwrap();
            let f = bar.fill.unwrap();
            assert_eq!((f.color, f.glass), (st.color(Role::Bar), Some(style::GLASS)));
            assert!(bar.solid && v.children[..30].iter().all(|c| !c.solid));
            let ink = |v: &View<u32>| v.label.as_ref().unwrap().color;
            assert_eq!(ink(&bar.children[0]), st.color(Role::OnSurface));
            assert_eq!(bar.children[1].fill.unwrap().color, st.color(Role::Accent));
            assert_eq!(ink(&bar.children[1].children[0]), st.color(Role::OnAccent));
            let still = t.shown().view(&Page { glass: false, ..look(st, &dark) }, &|t| t);
            let f = still.children.last().unwrap().fill.unwrap();
            assert!(f.glass.is_none() && f.color[3] > 0.9);
        }
    }

    #[test]
    fn an_apps_things_are_its_own() {
        let mut t = Tree { tile: 3, ..Tree::default() };
        t.apply(node(1, 0)).unwrap();
        for (sent, is) in [(5000, true), (0, false)] {
            t.apply(Msg::Morph(appproto::Morph { id: 1, thing: sent })).unwrap();
            t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();
            let st = style::Theme::default().resolve(&style::Choices::default(), None);
            let v = t.shown().view(&look(&st, &st), &|t| t);
            assert_eq!((v.children[0].morph.is_some(), v.children[0].unfold), (is, is));
            // Never the home's own (its tiles are 5000 and on), nor another app's.
            assert!(v.children[0].morph.is_none_or(|m| m > 1 << 62 && m != thing(4, 5000)));
        }
        assert!(t.apply(Msg::Morph(appproto::Morph { id: 9, thing: 1 })).is_err(), "no node 9");
    }

    /// Cards that scroll under a bar are plain see-through ones, all alike; without a bar they are glass, and so is
    /// a card that stays where it is.
    #[test]
    fn cards_that_scroll_under_a_bar_are_not_glass() {
        use appproto::Fill as F;
        use style::{Choices, Role, Theme};
        let st = Theme::default().resolve(&Choices::default(), None);
        for barred in [false, true] {
            let mut t = Tree::default();
            let fill = |id, r: Role| Msg::Fill(F { id, role: r as u8 + 1, ..Default::default() });
            for m in [node(1, 0), node(2, 1), node(3, 0), node(4, 0)] {
                t.apply(m).unwrap();
            }
            t.apply(Msg::Layout(appproto::Layout { id: 1, scroll: true, ..Default::default() })).unwrap();
            for m in [fill(2, Role::Surface), fill(3, Role::Surface)] {
                t.apply(m).unwrap();
            }
            if barred {
                t.apply(fill(4, Role::Bar)).unwrap();
            }
            t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();
            let v = t.shown().view(&look(&st, &st), &|t| t);
            let glass = |v: &View<u32>| v.fill.unwrap().glass.is_some();
            assert_eq!((glass(&v.children[0].children[0]), glass(&v.children[1])), (!barred, true));
        }
    }

    #[test]
    fn a_node_moves_among_its_siblings_only() {
        let mut t = Tree::default();
        for id in 1..=3 {
            t.apply(node(id, 0)).unwrap();
        }
        t.apply(node(4, 1)).unwrap();
        let mv = |id, index| Msg::Move(appproto::Move { id, index });
        for (id, index, order) in [(3, 0, [3, 1, 2]), (3, 1, [1, 3, 2]), (1, u32::MAX, [3, 2, 1]), (1, 2, [3, 2, 1])] {
            t.apply(mv(id, index)).unwrap();
            assert_eq!(t.nodes[&0].children, order);
        }
        assert_eq!(t.nodes[&1].children, [4]);
        assert!(t.apply(mv(0, 0)).is_err() && t.apply(mv(9, 0)).is_err());
    }

    /// Disabled: dimmed once (not again for each child), no taps under it; selected: the soft accent card and
    /// its ink on surface text, while text in a role of its own keeps it. A later State undoes both.
    #[test]
    fn states_are_drawn_by_the_system_and_pass_to_the_children() {
        use appproto::{Fill as F, State};
        use style::Role;
        let mut t = Tree::default();
        t.apply(node(1, 0)).unwrap();
        t.apply(node(2, 1)).unwrap();
        t.apply(node(3, 1)).unwrap();
        t.apply(Msg::Fill(F { id: 1, role: Role::Surface as u8 + 1, ..Default::default() })).unwrap();
        let label =
            |id, role: Role| Label { id, text: "x".into(), size: 10.0, role: role as u8 + 1, ..Default::default() };
        t.apply(Msg::Label(label(2, Role::OnSurface))).unwrap();
        t.apply(Msg::Label(label(3, Role::Danger))).unwrap();
        for id in 1..=3 {
            t.apply(Msg::Tap(Tap { id, tag: id })).unwrap();
        }
        let st = style::Style::default();
        let view = |t: &mut Tree| {
            t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();
            t.shown().view(&look(&st, &st), &|t| t)
        };
        t.apply(Msg::State(State { id: 1, disabled: true, selected: false })).unwrap();
        let v = view(&mut t);
        let card = &v.children[0];
        assert_eq!(card.opacity, style::DISABLED);
        assert!(card.children.iter().all(|c| c.opacity == 1.0), "dimmed once, at the node that said it");
        assert!(card.disabled, "the toolkit keeps taps from it and from what is under it");

        t.apply(Msg::State(State { id: 1, disabled: false, selected: true })).unwrap();
        let v = view(&mut t);
        let card = &v.children[0];
        assert_eq!(card.fill.unwrap().color, st.color(Role::Accent), "among panes: the accent itself");
        assert_eq!(card.children[0].label.as_ref().unwrap().color, st.color(Role::OnAccent));
        assert_eq!(card.children[1].label.as_ref().unwrap().color, st.color(Role::Danger));
        assert!(!card.disabled && card.opacity == 1.0);

        t.apply(Msg::State(State { id: 1, disabled: false, selected: false })).unwrap();
        let v = view(&mut t);
        assert!(v.children[0].fill.unwrap().glass.is_some());
        assert!(t.apply(Msg::State(State { id: 99, disabled: true, selected: false })).is_err(), "no node 99");
    }

    fn node(id: u32, parent: u32) -> Msg {
        Msg::Node(N { id, parent, index: u32::MAX })
    }

    #[test]
    fn a_surface_fixes_its_node_box_and_bad_sizes_are_refused() {
        use appproto::Surface;
        let mut t = Tree::new(2.0, 0);
        t.apply(node(1, 0)).unwrap();
        assert!(t.apply(Msg::Surface(Surface { id: 9, width: 10, height: 10 })).is_err(), "no node 9");
        assert!(t.apply(Msg::Surface(Surface { id: 1, width: 5000, height: 10 })).is_err());
        t.apply(Msg::Surface(Surface { id: 1, width: 200, height: 100 })).unwrap();
        t.apply(Msg::Commit(Commit { frame: 1 })).unwrap();
        let v = t.shown().view(&look(&style::Style::default(), &style::Style::default()), &|t| t);
        assert!(t.shown().custom(), "its look is its own");
        // A hint in the system's ink beside its pixels: still its own. A card of the system's: an app of the kit.
        t.apply(node(2, 0)).unwrap();
        let ink = style::Role::OnSurface as u8 + 1;
        t.apply(Msg::Label(Label { id: 2, text: "tap".into(), role: ink, ..Default::default() })).unwrap();
        t.apply(Msg::Commit(Commit { frame: 2 })).unwrap();
        assert!(t.shown().custom());
        let card = appproto::Fill { id: 2, role: style::Role::Surface as u8 + 1, ..Default::default() };
        t.apply(Msg::Fill(card)).unwrap();
        t.apply(Msg::Commit(Commit { frame: 3 })).unwrap();
        assert!(!t.shown().custom());
        let s = &v.children[0];
        assert_eq!((s.width, s.height), (Size::Fixed(100.0), Size::Fixed(50.0)));
        assert!(s.pixels.is_none(), "no frame presented yet");
    }

    #[test]
    fn edits_show_only_at_commit() {
        let mut t = Tree::default();
        t.apply(node(1, 0)).unwrap();
        t.apply(Msg::Label(Label { id: 1, text: "hi".into(), size: 20.0, ..Default::default() })).unwrap();
        t.apply(Msg::Tap(Tap { id: 1, tag: 5 })).unwrap();
        assert_eq!(t.shown().nodes.len(), 1, "nothing shown before the commit");
        assert!(t.apply(Msg::Commit(Commit { frame: 1 })).unwrap());
        let shown = t.shown();
        assert_eq!(shown.nodes.len(), 2);
        let v = shown.view(&look(&style::Style::default(), &style::Style::default()), &|tag| tag);
        assert_eq!(v.children.len(), 1);
        assert_eq!(v.children[0].on_tap, Some(5));
        assert_eq!(v.children[0].key, Some(key(0, 1)));
    }

    #[test]
    fn rule_breaking_messages_are_errors() {
        let mut t = Tree::default();
        assert!(t.apply(node(0, 0)).is_err(), "id 0");
        assert!(t.apply(node(1, 9)).is_err(), "no parent");
        t.apply(node(1, 0)).unwrap();
        assert!(t.apply(node(1, 0)).is_err(), "id in use");
        assert!(t.apply(Msg::Remove(Remove { id: 0 })).is_err(), "the root");
        let long = "x".repeat(MAX_TEXT + 1);
        assert!(t.apply(Msg::Label(Label { id: 1, text: long, ..Default::default() })).is_err());
        assert!(t.apply(Msg::Layout(Layout { id: 1, axis: 9, ..Default::default() })).is_err());
        assert!(t.apply(Msg::Layout(Layout { id: 1, padding: vec![1.0, 2.0], ..Default::default() })).is_err());
        let l = Layout { id: 1, width_kind: 1, width: f32::NAN, spacing: f32::INFINITY, ..Default::default() };
        t.apply(Msg::Layout(l)).unwrap();
        assert_eq!(t.nodes[&1].width, (1, 0.0));
        assert_eq!(t.nodes[&1].spacing, 0.0);
        assert!(t.apply(Msg::Tapped(appproto::Tapped { tag: 1 })).is_err(), "a system message");
    }

    #[test]
    fn depth_and_count_are_bounded_and_remove_takes_the_subtree() {
        let mut t = Tree::default();
        for id in 1..=MAX_DEPTH as u32 {
            t.apply(node(id, id - 1)).unwrap();
        }
        assert!(t.apply(node(1000, MAX_DEPTH as u32)).is_err(), "too deep");
        t.apply(Msg::Remove(Remove { id: 1 })).unwrap();
        assert_eq!(t.nodes.len(), 1, "the whole chain went");
        for id in 1..MAX_NODES as u32 {
            t.apply(node(id, 0)).unwrap();
        }
        assert!(t.apply(node(MAX_NODES as u32, 0)).is_err(), "too many");
    }

    #[test]
    fn the_text_of_fields_is_bounded_and_let_go() {
        let mut t = Tree::default();
        let field = |id, n: usize| Msg::Field(appproto::Field { id, text: "x".repeat(n), ..Default::default() });
        for id in 1..=65 {
            t.apply(node(id, 0)).unwrap();
        }
        assert!(t.apply(field(1, MAX_FIELD + 1)).is_err() && t.apply(field(99, 1)).is_err());
        for id in 1..=64 {
            t.apply(field(id, MAX_FIELD)).unwrap();
        }
        assert_eq!(t.held, MAX_HELD);
        t.apply(field(1, MAX_FIELD)).unwrap();
        assert!(t.apply(field(65, 1)).is_err());
        t.apply(Msg::Remove(Remove { id: 1 })).unwrap();
        t.apply(Msg::Remove(Remove { id: 65 })).unwrap();
        assert_eq!(t.held, MAX_HELD - MAX_FIELD);
    }

    #[test]
    fn a_long_text_is_cut_between_paragraphs_and_a_change_moves_only_the_cuts_near_it() {
        let long: String = (0..400).map(|i| format!("paragraph {i} {}\n", "word ".repeat(i % 13))).collect();
        for s in ["", "a", "a\n", "\n\n", &long, &"\n".repeat(9000), &"x".repeat(9000)] {
            let p = parts(s);
            assert_eq!((p[0].0, p[p.len() - 1].1), (0, s.len()));
            assert!(p.windows(2).all(|w| w[0].1 == w[1].0 && s[..w[0].1].ends_with('\n')));
            assert!(p.len() <= s.len() / PART.0 + 1);
        }
        let old: std::collections::HashSet<&str> = parts(&long).iter().map(|p| &long[p.0..p.1]).collect();
        let mut new = long.clone();
        new.insert_str(long.len() / 2, "typed\n");
        let changed = parts(&new).iter().filter(|p| !old.contains(&new[p.0..p.1])).count();
        assert!(old.len() > 20 && changed <= 4, "{changed} of {}", old.len());
    }
}
