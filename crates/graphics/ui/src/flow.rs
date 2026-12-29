//! One screen flows into the next (D156): of the views that leave and those that come in the same build, which becomes
//! which. Cards become cards like them, in the order of the page and over the shortest way, the words on them those of the
//! other; words on no card likewise. What has a place to open from ([`crate::View::morph`]), a whole page, and a row of a list that
//! only lost or gained some rows (that row is another thing, not the same one changed) come and go as they always did.

use crate::{FastSet, HashMap, Item, Rect, Role};

/// So many of a kind are looked at on each side at most: what a screen holds, and never a long search.
const MOST: usize = 40;
/// A card may become one up to this many times as wide or high.
const ALIKE: f32 = 3.0;
/// And words those up to this many times as large.
const LETTERS: f32 = 1.3;
/// How far cards, and words, go at most to become others (of the screen's height): further, one flies past what it has
/// nothing to do with, and fading is calmer.
const CARDS_GO: f32 = 0.45;
const WORDS_GO: f32 = 0.2;

/// The layers a card hands over, and words.
const CARD: &[Role] = &[Role::Shadow, Role::Fill, Role::Label];
const WORDS: &[Role] = &[Role::Label];

/// A view that leaves or comes, as it is seen.
pub struct Side {
    path: u64,
    parent: u64,
    thing: Option<u64>,
    /// The innermost card it is on, if that leaves (comes) too.
    on: Option<u64>,
    /// A card, else words; the height of its letters.
    card: bool,
    letters: f32,
    centre: [f32; 2],
    size: [f32; 2],
    offset: [f32; 2],
}

/// `from` becomes `to`: these layers, moved by `shift` from one's scrolled content to the other's.
pub struct Flow {
    pub from: u64,
    pub to: u64,
    pub roles: &'static [Role],
    pub shift: [f32; 2],
}

/// The views of `items` that `moves` says leave or come, are seen, and are `free` to become another.
pub fn sides<M>(
    items: &[Item<M>],
    moves: &dyn Fn(u64) -> bool,
    free: &dyn Fn(&Item<M>) -> bool,
    fx: &HashMap<u64, ([f32; 2], Rect)>,
    screen: [f32; 2],
) -> Vec<Side> {
    let mut cards: FastSet<u64> = FastSet::default();
    let (mut out, mut seen) = (vec![], [0usize; 2]);
    let all = Rect::new(0.0, 0.0, screen[0], screen[1]);
    for it in items.iter().filter(|it| moves(it.path)) {
        let card = it.fill.is_some();
        let letters = it.label.as_ref().map_or(0.0, |(l, _)| l.size * it.scale);
        let still = it.apart || it.opacity <= 0.0 || it.spring.response <= 0.0 || it.pixels.is_some();
        if (!card && letters <= 0.0) || still || it.fold.is_some() || it.fill.is_some_and(|f| f.wash) {
            continue;
        }
        let (offset, clip) = it.under.and_then(|p| fx.get(&p)).map_or(([0.0; 2], all), |f| (f.0, f.1.intersect(&all)));
        let centre = [it.centre[0] + offset[0], it.centre[1] + offset[1]];
        let size = [it.size[0] * it.scale, it.size[1] * it.scale];
        let r = Rect::new(centre[0] - size[0] * 0.5, centre[1] - size[1] * 0.5, size[0], size[1]);
        // A whole page is no card, and one nobody sees no place to come from.
        if !clip.intersects(&r) || (card && size[0] * size[1] >= screen[0] * screen[1] * 0.5) || !free(it) {
            continue;
        }
        let Some(n) = seen.get_mut(usize::from(card)).filter(|n| **n < MOST) else { continue };
        *n += 1;
        let mut above = it.line.iter().rev().skip(1);
        out.push(Side {
            path: it.path,
            parent: above.next().copied().unwrap_or(0),
            thing: it.marks.last().filter(|m| m.root == it.path).map(|m| m.id),
            on: it.line.iter().rev().skip(1).find(|p| cards.contains(p)).copied(),
            card,
            letters,
            centre,
            size,
            offset,
        });
        if card {
            cards.insert(it.path);
        }
    }
    out
}

/// The views that hold cards of which some stay just as they were, words and all: lists that lost or gained a row, not other
/// pages. With the size of one that stayed: a row is like it.
pub fn lists<M>(old: &[Item<M>], new: &[Item<M>]) -> Vec<(u64, [f32; 2])> {
    let card = |it: &&Item<M>| it.fill.is_some_and(|f| !f.wash) && it.opacity > 0.0;
    let was: HashMap<u64, &Item<M>> = old.iter().filter(card).map(|it| (it.path, it)).collect();
    // (What is on a card comes right after it.)
    let says = |all: &[Item<M>], i: usize, path: u64| -> Vec<String> {
        let on = all.iter().skip(i).take_while(|x| x.line.contains(&path));
        on.filter_map(|x| x.label.as_ref()).map(|(l, _)| l.text.to_string()).collect()
    };
    let at_old: HashMap<u64, usize> = old.iter().enumerate().map(|(i, it)| (it.path, i)).collect();
    let mut out = vec![];
    for (i, it) in new.iter().enumerate().filter(|(_, it)| card(it) && was.contains_key(&it.path)) {
        let words = says(new, i, it.path);
        let Some(&o) = at_old.get(&it.path) else { continue };
        if !words.is_empty() && words == says(old, o, it.path) {
            out.push((
                it.line.iter().rev().nth(1).copied().unwrap_or(0),
                [it.size[0] * it.scale, it.size[1] * it.scale],
            ));
        }
    }
    out
}

/// Which becomes which. `lists`: see [`lists`].
pub fn pairs(olds: &[Side], news: &[Side], lists: &[(u64, [f32; 2])], height: f32) -> Vec<Flow> {
    let mut found = Pairs { by_old: HashMap::default(), by_new: FastSet::default(), out: vec![] };
    if olds.is_empty() || news.is_empty() {
        return found.out;
    }
    let near = |a: f32, b: f32, k: f32| a > 0.0 && b > 0.0 && a <= b * k && b <= a * k;
    let like = |a: [f32; 2], b: [f32; 2], k: f32| [0, 1].iter().all(|&i: &usize| near(at(a, i), at(b, i), k));
    let row = |a: &Side, b: &Side| {
        a.parent == b.parent
            && lists.iter().any(|l| l.0 == a.parent && (like(l.1, a.size, 1.5) || like(l.1, b.size, 1.5)))
    };
    let cards = |a: &Side, b: &Side| a.card && b.card && like(a.size, b.size, ALIKE);
    let words = |a: &Side, b: &Side| !a.card && !b.card && near(a.letters, b.letters, LETTERS);
    // Those named the same come first, whatever they look like.
    for a in olds.iter().filter(|a| a.thing.is_some()) {
        if let Some(b) = news.iter().find(|b| b.thing == a.thing && a.card == b.card) {
            found.add(a, b);
        }
    }
    // Cards: outer ones and those on another each among themselves.
    found.in_order(olds, news, height * CARDS_GO, &|a, b, _| {
        cards(a, b) && !row(a, b) && a.on.is_none() && b.on.is_none()
    });
    found.in_order(olds, news, height * CARDS_GO, &|a, b, f| {
        cards(a, b) && a.on.and_then(|c| f.get(&c)).is_some_and(|c| b.on == Some(*c))
    });
    // Words: on cards that became one another in their order, else as cards.
    for a in olds.iter().filter(|a| !a.card) {
        let Some(card) = a.on.and_then(|c| found.by_old.get(&c)).copied() else { continue };
        let on = |b: &&Side| b.on == Some(card) && !found.by_new.contains(&b.path) && words(a, b);
        if let Some(b) = news.iter().find(on) {
            found.add(a, b);
        }
    }
    found.in_order(olds, news, height * WORDS_GO, &|a, b, _| {
        words(a, b) && !row(a, b) && a.on.is_none() && b.on.is_none()
    });
    found.out
}

/// Whether an old and a new one may be a pair, given those found (old to new).
type May<'a> = &'a dyn Fn(&Side, &Side, &HashMap<u64, u64>) -> bool;

struct Pairs {
    by_old: HashMap<u64, u64>,
    by_new: FastSet<u64>,
    out: Vec<Flow>,
}

impl Pairs {
    fn add(&mut self, a: &Side, b: &Side) {
        if self.by_old.contains_key(&a.path) || !self.by_new.insert(b.path) {
            return;
        }
        self.by_old.insert(a.path, b.path);
        let shift = [at(a.offset, 0) - at(b.offset, 0), at(a.offset, 1) - at(b.offset, 1)];
        let roles = if a.card { CARD } else { WORDS };
        self.out.push(Flow { from: a.path, to: b.path, roles, shift });
    }

    /// Pairs those that `may` be one and are no more than `most` apart, in the order of the page (no two cross each other
    /// on their way), over the shortest way together: one left alone counts as half of `most`.
    fn in_order(&mut self, olds: &[Side], news: &[Side], most: f32, may: May<'_>) {
        let olds: Vec<&Side> = olds.iter().filter(|a| !self.by_old.contains_key(&a.path)).collect();
        let news: Vec<&Side> = news.iter().filter(|b| !self.by_new.contains(&b.path)).collect();
        // The least way for what is left from each old one and each new one on, row by row from the end.
        let alone = most * 0.5;
        let mut below: Vec<f32> = (0..=news.len()).rev().map(|n| n as f32 * alone).collect();
        let mut takes = vec![];
        for a in olds.iter().rev() {
            let mut best = below.last().map_or(0.0, |b| b + alone);
            let (mut line, mut took) = (vec![best], vec![Step::Old]);
            for (n, b) in news.iter().enumerate().rev() {
                let get = |i: usize| below.get(i).copied().unwrap_or(f32::MAX);
                let (skip_new, skip_old, both) = (best + alone, get(n) + alone, get(n + 1) + far(a, b));
                let mut step = Step::New;
                best = skip_new;
                if skip_old < best {
                    (best, step) = (skip_old, Step::Old);
                }
                if both < best && may(a, b, &self.by_old) {
                    (best, step) = (both, Step::Both);
                }
                line.push(best);
                took.push(step);
            }
            line.reverse();
            took.reverse();
            below = line;
            takes.push(took);
        }
        takes.reverse();
        let (mut i, mut n) = (0, 0);
        while let (Some(a), Some(step)) = (olds.get(i), takes.get(i).and_then(|t| t.get(n))) {
            match step {
                Step::Old => i += 1,
                Step::New => n += 1,
                Step::Both => {
                    if let Some(b) = news.get(n) {
                        self.add(a, b);
                    }
                    (i, n) = (i + 1, n + 1);
                }
            }
        }
    }
}

/// What the best way does first with an old and a new one: leaves one of them alone, or makes them a pair.
#[derive(Clone, Copy)]
enum Step {
    Old,
    New,
    Both,
}

/// How far one is from the other, in place and size.
fn far(a: &Side, b: &Side) -> f32 {
    let d = |a: [f32; 2], b: [f32; 2]| (at(a, 0) - at(b, 0)).hypot(at(a, 1) - at(b, 1));
    d(a.centre, b.centre) + d(a.size, b.size) * 0.5
}

fn at(v: [f32; 2], i: usize) -> f32 {
    let [x, y] = v;
    if i == 0 { x } else { y }
}
