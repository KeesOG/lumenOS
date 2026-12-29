//! Stack layout (D32): one measure pass (the size a view wants inside a limit) and one place pass (the frame it
//! gets). Everything here is in pixels: units times `unit`.

use crate::view::{Align, Axis, Cross, Label, Main, Size, Spot, View};
use render::FastMap;
use render::Rect;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

/// A view's frame in pixels, in pre-order (a view, then its children's subtrees).
pub fn layout<M>(root: &View<M>, frame: Rect, unit: f32) -> Vec<Rect> {
    layout_with(root, frame, unit, &mut Texts::default())
}

/// [`layout`], measuring text through `texts` (kept between layouts: a rebuild measures only new text).
pub fn layout_with<M>(root: &View<M>, frame: Rect, unit: f32, texts: &mut Texts) -> Vec<Rect> {
    texts.next();
    let mut out = Vec::new();
    place(root, frame, unit, texts, &mut out);
    out
}

/// How a text is set: font, pixel size, width limit.
type Set = (render::FontKey, u32, u32);

/// The layout under way, counted through the process: a size a view keeps ([`Measured`]) holds for that one only.
static LAYOUTS: AtomicU64 = AtomicU64::new(1);

/// The size a view was last measured to: in which layout (0: none), for which width. Not for which height: what a
/// view wants does not depend on the height it is offered (text wraps by width, and nothing is cut to fit).
pub type Measured = Cell<(u64, f32, [f32; 2])>;

/// Letters (bytes) kept before what was not used since is let go: some screens full of text.
const KEPT: usize = 32 << 10;

/// What text measured to: (font, pixel size, width limit, text) -> laid-out width and height. Holds what the pages of
/// late used, so one gone back to measures nothing; bounded by [`KEPT`], twice, and one layout's own text.
#[derive(Default)]
pub struct Texts {
    /// The layout under way; 0: sizes are not kept in the views.
    layout: u64,
    /// Bytes of text in `now`.
    held: usize,
    now: FastMap<Set, FastMap<String, [f32; 2]>>,
    last: FastMap<Set, FastMap<String, [f32; 2]>>,
    /// Text laid out (not found) since this was made: for tests and logs.
    pub misses: u64,
}

impl Texts {
    fn next(&mut self) {
        self.layout = LAYOUTS.fetch_add(1, Ordering::Relaxed);
        if self.held > KEPT {
            self.last = std::mem::take(&mut self.now);
            self.held = 0;
        }
    }

    fn size(&mut self, lb: &Label, px: f32, max_w: f32) -> [f32; 2] {
        // (Found by the text itself, no copy made: this is asked several times for each text of every build.)
        let set = (lb.font.key(), px.to_bits(), max_w.to_bits());
        if let Some(&s) = self.now.get(&set).and_then(|m| m.get(&lb.text)) {
            return s;
        }
        let (text, s) = match self.last.get_mut(&set).and_then(|m| m.remove_entry(&lb.text)) {
            Some(kept) => kept,
            None => {
                self.misses += 1;
                let lay = text::layout(&lb.font.0, &lb.text, px, max_w);
                (lb.text.clone(), [lay.width, lay.height])
            }
        };
        self.held = self.held.saturating_add(text.len());
        self.now.entry(set).or_default().insert(text, s);
        s
    }
}

fn fixed(s: Size, unit: f32) -> Option<f32> {
    match s {
        Size::Fixed(v) => Some(v * unit),
        _ => None,
    }
}

/// The size `v` wants when it may be at most `max` (either side may be infinite).
///
/// Placing asks for each view again at every level above it: in a layout the answer is kept in the view, so that a
/// page is measured once and not once a level.
pub fn measure<M>(v: &View<M>, max: [f32; 2], unit: f32, tx: &mut Texts) -> [f32; 2] {
    // What stands in a text takes no room.
    if v.spot.is_some() {
        return [0.0; 2];
    }
    let (layout, width, size) = v.measured.get();
    if layout == tx.layout && layout != 0 && width == max[0] {
        return size;
    }
    let size = want(v, max, unit, tx);
    v.measured.set((tx.layout, max[0], size));
    size
}

fn want<M>(v: &View<M>, max: [f32; 2], unit: f32, tx: &mut Texts) -> [f32; 2] {
    let [l, t, r, b] = v.padding.map(|p| p * unit);
    let (fw, fh) = (fixed(v.width, unit), fixed(v.height, unit));
    if let (Some(w), Some(h)) = (fw, fh) {
        return [w, h];
    }
    let inner = [fw.unwrap_or(max[0]) - l - r, fh.unwrap_or(max[1]) - t - b].map(|x| x.max(0.0));
    let mut content = [0.0f32; 2];
    if let Some(lb) = &v.label {
        content = tx.size(lb, lb.size * unit, inner[0]);
    }
    let gap = v.spacing * unit * v.children.len().saturating_sub(1) as f32;
    let kids = match v.axis {
        Axis::Row if !v.scroll && inner[0].is_finite() => {
            // A child that grows along a row is as wide as its share of what the others leave: it is measured
            // at that width (text in it wraps there), not at the whole row's, so the row is as tall as it needs.
            let grows = |c: &View<M>| matches!(c.width, Size::Grow(_));
            let weight = |c: &View<M>| if let Size::Grow(w) = c.width { w.max(0.0) } else { 0.0 };
            let mut a = [gap, 0.0f32];
            for c in v.children.iter().filter(|c| !grows(c)) {
                let k = measure(c, inner, unit, tx);
                a = [a[0] + k[0], a[1].max(k[1])];
            }
            let (room, weights) = ((inner[0] - a[0]).max(0.0), v.children.iter().map(weight).sum::<f32>());
            for c in v.children.iter().filter(|c| grows(c)) {
                let share = if weights > 0.0 { room * weight(c) / weights } else { room };
                let k = measure(c, [share, inner[1]], unit, tx);
                a = [a[0] + k[0], a[1].max(k[1])];
            }
            a
        }
        _ => {
            let kids = v.children.iter().map(|c| measure(c, inner, unit, tx));
            match v.axis {
                Axis::Column => kids.fold([0.0f32, gap], |a, k| [a[0].max(k[0]), a[1] + k[1]]),
                Axis::Row => kids.fold([gap, 0.0f32], |a, k| [a[0] + k[0], a[1].max(k[1])]),
                Axis::Stack => kids.fold([0.0f32; 2], |a, k| [a[0].max(k[0]), a[1].max(k[1])]),
            }
        }
    };
    if !v.children.is_empty() {
        content = [content[0].max(kids[0]), content[1].max(kids[1])];
    }
    [fw.unwrap_or(content[0] + l + r), fh.unwrap_or(content[1] + t + b)]
}

/// How far in from the left a line of `width` starts in a box `room` wide (as the renderer sets it).
pub(crate) fn lead(align: Align, width: f32, room: f32) -> f32 {
    match align {
        Align::Start => 0.0,
        Align::Center => ((room - width) * 0.5).max(0.0),
        Align::End => (room - width).max(0.0),
    }
}

/// The frame of a view at `spot` in the text `lay`, set in the box `c`; `w`: how wide a cursor is (pixels).
fn spotted(spot: Spot, lay: &text::Layout, align: Align, c: Rect, w: f32, unit: f32) -> Rect {
    let h = lay.line_height;
    let at = |byte: usize| {
        let (n, x) = lay.caret(byte);
        (n, x + lay.lines.get(n).map_or(0.0, |l| lead(align, l.width, c.w)))
    };
    let on = |n: usize, x0: f32, x1: f32, lines: usize| {
        let (x0, x1) = (x0.clamp(0.0, c.w), x1.clamp(0.0, c.w));
        Rect::new(c.x + x0, c.y + n as f32 * h, (x1 - x0).max(0.0), lines as f32 * h)
    };
    match spot {
        Spot::Caret(b) => {
            let (n, x) = at(b);
            // (At either end of a full line a cursor stays inside; a wider view keeps its middle there.)
            let half = (w * 0.5).min(unit);
            Rect::new(c.x + x.min(c.w - half).max(half) - w * 0.5, c.y + n as f32 * h, w, h)
        }
        Spot::Over(from, to, piece) => {
            let ((n0, x0), (n1, x1)) = (at(from), at(to));
            match piece {
                0 => on(n0, x0, if n1 > n0 { c.w } else { x1 }, 1),
                1 => on(n0 + 1, 0.0, c.w, n1.saturating_sub(n0 + 1)),
                _ => on(n1, 0.0, if n1 > n0 { x1 } else { 0.0 }, 1),
            }
        }
    }
}

fn place<M>(v: &View<M>, frame: Rect, unit: f32, tx: &mut Texts, out: &mut Vec<Rect>) {
    out.push(frame);
    let [l, t, r, b] = v.padding.map(|p| p * unit);
    let c = Rect::new(frame.x + l, frame.y + t, (frame.w - l - r).max(0.0), (frame.h - t - b).max(0.0));
    if v.children.is_empty() {
        return;
    }
    // Along (main) and across (cross) the stacking direction, as (position, length) pairs of the content box.
    let along = v.axis == Axis::Row;
    let (m0, mlen, c0, clen) = if along { (c.x, c.w, c.y, c.h) } else { (c.y, c.h, c.x, c.w) };
    let pick = |s: [f32; 2]| if along { (s[0], s[1]) } else { (s[1], s[0]) };
    let rule = |k: &View<M>| if along { (k.width, k.height) } else { (k.height, k.width) };
    let cross_place = |len: f32, avail: f32, start: f32, how: Cross| match how {
        Cross::Start | Cross::Stretch => start,
        Cross::Center => start + (avail - len) * 0.5,
        Cross::End => start + avail - len,
    };
    // A scrolling view's children are as long as they want along it.
    let mut limit = [c.w, c.h];
    if v.scroll && v.axis != Axis::Stack {
        // Unbounded along the scroll: across for a row, down for a column.
        if along { limit[0] = f32::INFINITY } else { limit[1] = f32::INFINITY }
    }
    if v.axis == Axis::Stack {
        let mut lay = None;
        for k in &v.children {
            if let (Some(spot), Some(lb)) = (k.spot, &v.label) {
                let lay = lay.get_or_insert_with(|| text::layout(&lb.font.0, &lb.text, lb.size * unit, c.w));
                let r = spotted(spot, lay, lb.align, c, fixed(k.width, unit).unwrap_or(unit), unit);
                place(k, r, unit, tx, out);
                continue;
            }
            let want = measure(k, limit, unit, tx);
            let side = |s: Size, want: f32, avail: f32| match s {
                Size::Fixed(x) => x * unit,
                Size::Grow(_) => avail,
                Size::Auto if v.cross == Cross::Stretch => avail,
                Size::Auto => want.min(avail),
            };
            let (w, h) = (side(k.width, want[0], c.w), side(k.height, want[1], c.h));
            let x = cross_place(w, c.w, c.x, v.cross);
            let y = cross_place(h, c.h, c.y, v.cross);
            place(k, Rect::new(x, y, w, h), unit, tx, out);
        }
        return;
    }
    let gap = v.spacing * unit;
    let n = v.children.len();
    // In a scrolling view there is no room to share: growing children are their own length.
    let grows = |k: &View<M>| !v.scroll && matches!(rule(k).0, Size::Grow(_));
    // (One that grows along a row is measured below, at the width it gets.)
    let wants: Vec<[f32; 2]> =
        (v.children.iter()).map(|k| if along && grows(k) { [0.0; 2] } else { measure(k, limit, unit, tx) }).collect();
    let weights: f32 = v
        .children
        .iter()
        .filter(|k| grows(k))
        .map(|k| if let Size::Grow(w) = rule(k).0 { w.max(0.0) } else { 0.0 })
        .sum();
    let fixed_len: f32 = v.children.iter().zip(&wants).filter(|(k, _)| !grows(k)).map(|(_, s)| pick(*s).0).sum();
    let room = (mlen - fixed_len - gap * (n - 1) as f32).max(0.0);
    let (mut pos, between) = if weights > 0.0 {
        (m0, gap)
    } else {
        match v.main {
            Main::Start => (m0, gap),
            Main::Center => (m0 + room * 0.5, gap),
            Main::End => (m0 + room, gap),
            Main::Between if n > 1 => (m0, gap + room / (n - 1) as f32),
            Main::Between => (m0, gap),
        }
    };
    for (k, want) in v.children.iter().zip(&wants) {
        let (rm, rc) = rule(k);
        let (wm, wc) = pick(*want);
        let len = match rm {
            Size::Grow(w) if grows(k) => room * w.max(0.0) / weights,
            _ => wm,
        };
        // Across a row, a growing child is as tall as it is at the width it gets (see `measure`).
        let wc = if along && grows(k) { measure(k, [len, limit[1]], unit, tx)[1] } else { wc };
        let across = match rc {
            Size::Fixed(x) => x * unit,
            Size::Grow(_) => clen,
            Size::Auto if v.cross == Cross::Stretch => clen,
            Size::Auto => wc.min(clen),
        };
        let cpos = cross_place(across, clen, c0, v.cross);
        let r = if along { Rect::new(pos, cpos, len, across) } else { Rect::new(cpos, pos, across, len) };
        place(k, r, unit, tx, out);
        pos += len + between;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{column, row, spacer, stack};

    type V = View<()>;

    #[test]
    fn columns_stack_children_with_padding_and_spacing() {
        let v: V = column(vec![spacer().size(50.0, 20.0), spacer().size(30.0, 10.0)]).padding(5.0).spacing(4.0);
        assert_eq!(measure(&v, [1000.0; 2], 1.0, &mut Texts::default()), [60.0, 44.0]);
        let f = layout(&v, Rect::new(0.0, 0.0, 200.0, 300.0), 2.0);
        // Unit 2: padding 10, spacing 8; stretch keeps fixed widths.
        assert_eq!(f[1], Rect::new(10.0, 10.0, 100.0, 40.0));
        assert_eq!(f[2], Rect::new(10.0, 58.0, 60.0, 20.0));
    }

    #[test]
    fn grow_shares_the_room_left_by_weight() {
        let v: V = row(vec![spacer().size(40.0, 10.0), spacer().grow(1.0), spacer().grow(3.0)]).spacing(10.0);
        let f = layout(&v, Rect::new(0.0, 0.0, 240.0, 50.0), 1.0);
        // 240 - 40 - 2*10 = 180 left: 45 and 135; across, grow fills.
        assert_eq!(f[1], Rect::new(0.0, 0.0, 40.0, 10.0));
        assert_eq!(f[2], Rect::new(50.0, 0.0, 45.0, 50.0));
        assert_eq!(f[3], Rect::new(105.0, 0.0, 135.0, 50.0));
    }

    #[test]
    fn text_that_grows_in_a_row_wraps_at_the_width_it_gets_and_the_row_is_as_tall() {
        use crate::view::text;
        let font = render::FontRef::new(
            text::Font::new(include_bytes!("../../../../data/fonts/inter/Inter-Regular.ttf").to_vec()).unwrap(),
        );
        let words = "The key is tied to this phone's chip";
        let alone: V = text(words, &font, 16.0);
        let [w, h] = measure(&alone, [1000.0, 100.0], 1.0, &mut Texts::default());
        let line = Rect::new(0.0, 0.0, w, h);
        // Alone the text fits the 300 wide row in one line; beside a dot of 60 it does not, and wraps.
        assert!(line.w < 300.0 && line.w > 240.0, "{}", line.w);
        let v: V = column(vec![
            row(vec![spacer().size(60.0, 12.0), text(words, &font, 16.0).width(Size::Grow(1.0))]).cross(Cross::Center),
            spacer().size(10.0, 10.0),
        ]);
        let f = layout(&v, Rect::new(0.0, 0.0, 300.0, 400.0), 1.0);
        let (the_row, the_text, below) = (f[1], f[3], f[4]);
        assert_eq!(the_text.w, 240.0);
        assert!(the_text.h > line.h * 1.5, "two lines: {} against one of {}", the_text.h, line.h);
        // The row holds both lines, and what follows starts under them.
        assert_eq!((the_row.h, below.y), (the_text.h, the_text.h));
        assert_eq!(the_text.y, 0.0);
    }

    #[test]
    fn a_page_is_measured_once_however_deep_and_a_layout_never_takes_the_size_of_another() {
        use crate::view::text;
        let font = render::FontRef::new(
            text::Font::new(include_bytes!("../../../../data/fonts/inter/Inter-Regular.ttf").to_vec()).unwrap(),
        );
        // A word twelve boxes deep.
        let deep = || {
            let mut v: V = text("a word", &font, 16.0);
            for _ in 0..12 {
                v = column(vec![v]).padding(1.0);
            }
            v
        };
        let v = deep();
        let screen = Rect::new(0.0, 0.0, 300.0, 400.0);
        let mut tx = Texts::default();
        let one = layout_with(&v, screen, 1.0, &mut tx);
        // The same view again at another scale, and at another width: as if it was never measured.
        let two = layout_with(&v, screen, 2.0, &mut tx);
        assert_eq!(two, layout(&deep(), screen, 2.0));
        assert!(two[12].h > one[12].h * 1.9);
        assert_eq!(layout_with(&v, screen, 1.0, &mut tx), one);
        // What was measured on a page is still known on coming back to it; text without end is let go.
        let known = tx.misses;
        layout_with(&v, screen, 1.0, &mut tx);
        assert_eq!(tx.misses, known);
        for i in 0..400 {
            let long: V = text(format!("{i:0500}"), &font, 8.0);
            layout_with(&long, screen, 1.0, &mut tx);
        }
        let bytes = |m: &FastMap<Set, FastMap<String, [f32; 2]>>| -> usize {
            m.values().flat_map(|t| t.keys()).map(String::len).sum()
        };
        assert!(bytes(&tx.now) + bytes(&tx.last) <= 2 * KEPT + 1000);
    }

    #[test]
    fn alignment_along_and_across() {
        let kids = || vec![spacer::<()>().size(20.0, 10.0), spacer().size(20.0, 30.0)];
        let f = layout(&row(kids()).main(Main::End).cross(Cross::Center), Rect::new(0.0, 0.0, 100.0, 50.0), 1.0);
        assert_eq!(f[1], Rect::new(60.0, 20.0, 20.0, 10.0));
        assert_eq!(f[2], Rect::new(80.0, 10.0, 20.0, 30.0));
        let f = layout(&row(kids()).main(Main::Between), Rect::new(0.0, 0.0, 100.0, 50.0), 1.0);
        assert_eq!((f[1].x, f[2].x), (0.0, 80.0));
        let f = layout(&column(kids()).main(Main::Center).cross(Cross::End), Rect::new(0.0, 0.0, 100.0, 100.0), 1.0);
        assert_eq!(f[1], Rect::new(80.0, 30.0, 20.0, 10.0));
    }

    #[test]
    fn stacks_overlay_and_nested_trees_come_out_in_pre_order() {
        let v: V = stack(vec![column(vec![spacer().size(10.0, 10.0)]).padding(2.0), spacer().size(5.0, 5.0)])
            .cross(Cross::Center);
        let f = layout(&v, Rect::new(0.0, 0.0, 100.0, 100.0), 1.0);
        assert_eq!(f.len(), 4);
        assert_eq!(f[1], Rect::new(43.0, 43.0, 14.0, 14.0));
        assert_eq!(f[2], Rect::new(45.0, 45.0, 10.0, 10.0));
        assert_eq!(f[3], Rect::new(47.5, 47.5, 5.0, 5.0));
    }
}
