//! Layout of simple scripts (D31): characters to glyphs by the font's cmap, standard ligatures, kerning, and lines
//! broken greedily at spaces (or inside a word too long for a line). Left to right only. Positions are in pixels,
//! y down, from the box's top-left; a full OpenType shaper can replace the glyph step without changing this API.

use crate::font::Font;

/// A placed glyph: its pen position on the baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub id: u16,
    pub x: f32,
    pub y: f32,
    /// Byte index in the text of the first character it shows.
    pub cluster: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub glyphs: Vec<Glyph>,
    /// Ink advance without trailing spaces.
    pub width: f32,
    pub baseline: f32,
    /// The first byte of the text on it, and where a cursor at its end stands: before the space a wrap came after.
    pub start: usize,
    pub stop: usize,
    /// The pen after its last glyph, trailing spaces included.
    pub end: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub lines: Vec<Line>,
    /// The widest line.
    pub width: f32,
    /// From the top of the first line's ascender to the bottom of the last line's descender.
    pub height: f32,
    pub line_height: f32,
}

impl Layout {
    pub fn glyphs(&self) -> impl Iterator<Item = &Glyph> {
        self.lines.iter().flat_map(|l| &l.glyphs)
    }

    /// Where a cursor before byte `at` stands: the line it is on, and how far along it.
    pub fn caret(&self, at: usize) -> (usize, f32) {
        let n = self.lines.iter().rposition(|l| l.start <= at).unwrap_or(0);
        let Some(l) = self.lines.get(n) else { return (0, 0.0) };
        (n, l.glyphs.iter().find(|g| g.cluster >= at).map_or(l.end, |g| g.x))
    }

    /// The byte of the text a finger at (x, y) means: the nearest place between two characters of that line.
    pub fn at(&self, x: f32, y: f32) -> usize {
        let n = (y / self.line_height.max(1.0)).max(0.0) as usize;
        let Some(l) = self.lines.get(n.min(self.lines.len().saturating_sub(1))) else { return 0 };
        let places = l.glyphs.iter().filter(|g| g.cluster <= l.stop).map(|g| (g.x, g.cluster));
        let end = if l.glyphs.last().is_some_and(|g| g.cluster >= l.stop) { None } else { Some((l.end, l.stop)) };
        let near = |p: &(f32, usize)| (p.0 - x).abs();
        places.chain(end).min_by(|a, b| near(a).total_cmp(&near(b))).map_or(l.start, |p| p.1)
    }
}

/// One glyph of a paragraph before lines: id, advance (kerning included), source byte index, whether it is a space.
struct Shaped {
    id: u16,
    /// The glyph's own advance, no kerning: where its right edge is.
    own: f32,
    adv: f32,
    cluster: usize,
    space: bool,
}

/// Bytes of text from which looking letters up once pays for the memory it takes.
const LONG: usize = 256;

/// What a long text has looked up in its font: letters and pairs come back all the time, and each costs searches through
/// the font's tables (1.1 µs a letter on the cheapest phone, 38 ms a key in a text of 16 KiB). It lasts one layout.
struct Memo {
    /// By ASCII letter: its glyph + 1.
    glyphs: [u32; 128],
    /// By the glyph's low bits: the glyph + 1, its advance, whether a ligature may begin with it.
    own: Vec<(u32, u16, bool)>,
    /// By a hash of the pair: the pair, its kerning, whether it is one.
    pairs: Vec<(u32, i16, bool)>,
}

impl Memo {
    fn new() -> Memo {
        Memo { glyphs: [0; 128], own: vec![(0, 0, false); 512], pairs: vec![(0, 0, false); 2048] }
    }

    fn glyph(&mut self, font: &Font, c: char) -> u16 {
        match self.glyphs.get_mut(c as usize) {
            Some(g) => {
                if *g == 0 {
                    *g = u32::from(font.glyph(c)) + 1;
                }
                (*g - 1) as u16
            }
            None => font.glyph(c),
        }
    }

    /// Its advance, and whether a ligature may begin with it.
    fn own(&mut self, font: &Font, g: u16) -> (u16, bool) {
        let fresh = || (u32::from(g) + 1, font.advance(g), font.begins_ligature(g));
        let Some(e) = self.own.get_mut(usize::from(g) % 512) else { return (font.advance(g), true) };
        if e.0 != u32::from(g) + 1 {
            *e = fresh();
        }
        (e.1, e.2)
    }

    fn kerning(&mut self, font: &Font, a: u16, b: u16) -> i16 {
        let pair = u32::from(a) << 16 | u32::from(b);
        let at = pair.wrapping_mul(0x9e37_79b1) >> 21;
        let Some(e) = self.pairs.get_mut(at as usize) else { return font.kerning(a, b) };
        if !e.2 || e.0 != pair {
            *e = (pair, font.kerning(a, b), true);
        }
        e.1
    }
}

fn shape(font: &Font, text: &str, start: usize, scale: f32, memo: &mut Option<Memo>) -> Vec<Shaped> {
    let chars: Vec<(usize, char)> = text.char_indices().map(|(i, c)| (start + i, c)).collect();
    let ids: Vec<u16> = match memo {
        Some(m) => chars.iter().map(|&(_, c)| m.glyph(font, c)).collect(),
        None => chars.iter().map(|&(_, c)| font.glyph(c)).collect(),
    };
    let mut out: Vec<Shaped> = Vec::with_capacity(ids.len());
    let mut i = 0;
    while let (Some(rest), Some(&(cluster, c))) = (ids.get(i..), chars.get(i)) {
        let Some(&own) = rest.first() else { break };
        let may = memo.as_mut().is_none_or(|m| m.own(font, own).1);
        let (id, n) = may.then(|| font.ligature(rest)).flatten().unwrap_or((own, 1));
        out.push(Shaped { id, own: 0.0, adv: 0.0, cluster, space: c.is_whitespace() });
        i += n.max(1);
    }
    let mut next = out.iter().skip(1).map(|g| g.id).collect::<Vec<_>>().into_iter();
    for g in &mut out {
        let next = next.next();
        let (kern, own) = match memo {
            Some(m) => (next.map_or(0, |n| m.kerning(font, g.id, n)), m.own(font, g.id).0),
            None => (next.map_or(0, |n| font.kerning(g.id, n)), font.advance(g.id)),
        };
        let own = own as f32;
        (g.own, g.adv) = (own * scale, (own + kern as f32) * scale);
    }
    out
}

/// Lays `text` out at `size` pixels per em in lines no wider than `max_width` (`f32::INFINITY`: no wrapping).
pub fn layout(font: &Font, text: &str, size: f32, max_width: f32) -> Layout {
    // (A width that was measured, had padding added and taken off again can come back a hair less: no reason to break.)
    let max_width = max_width + 1.0 / 64.0;
    let m = font.metrics;
    let scale = size / m.units_per_em as f32;
    let (asc, desc) = (m.ascender as f32 * scale, -(m.descender as f32) * scale);
    let line_height = (asc + desc + m.line_gap as f32 * scale).ceil();
    let mut lines: Vec<Vec<(u16, f32, usize, bool)>> = vec![]; // (id, x, cluster, space)
    // The bytes each line starts at and its paragraph ends at, and the pen at its end.
    let mut spans: Vec<(usize, usize, f32)> = vec![];
    let mut start = 0;
    let mut memo = (text.len() >= LONG).then(Memo::new);
    for para in text.split('\n') {
        let shaped = shape(font, para, start, scale, &mut memo);
        let (mut from, stop) = (start, start + para.len());
        start += para.len() + 1;
        let mut line: Vec<(u16, f32, usize, bool)> = vec![];
        let mut x = 0.0f32;
        let mut i = 0;
        while i < shaped.len() {
            // The next word: non-spaces, then the spaces after it.
            let mut j = i;
            while shaped.get(j).is_some_and(|g| !g.space) {
                j += 1;
            }
            let word = shaped.get(i..j).unwrap_or_default();
            // Where the word would end: the right edge of its last glyph, summed the way the glyphs are placed and
            // the line's width is reported below. So a text laid out again in the width it measured to breaks at
            // the same places (a sum in another order differs in the last bit, and wrapped a lone word).
            let edge = |from: f32, g: &Shaped| from + g.own;
            let (mut end, mut right) = (x, x);
            for g in word {
                right = edge(end, g);
                end += g.adv;
            }
            if right > max_width && !line.is_empty() {
                spans.push((from, stop, x));
                from = word.first().map_or(from, |g| g.cluster);
                lines.push(std::mem::take(&mut line));
                x = 0.0;
            }
            for g in word {
                // A word wider than a whole line breaks where it must.
                if edge(x, g) > max_width && !line.is_empty() && x > 0.0 {
                    spans.push((from, stop, x));
                    from = g.cluster;
                    lines.push(std::mem::take(&mut line));
                    x = 0.0;
                }
                line.push((g.id, x, g.cluster, false));
                x += g.adv;
            }
            // Spaces stay on the line they end (a wrap only ever comes before a word).
            while let Some(g) = shaped.get(j).filter(|g| g.space) {
                line.push((g.id, x, g.cluster, true));
                x += g.adv;
                j += 1;
            }
            i = j;
        }
        spans.push((from, stop, x));
        lines.push(line);
    }
    // Whether the next line goes on with the same paragraph.
    let wraps: Vec<bool> = spans.windows(2).map(|w| matches!(w, [a, b] if b.0 <= a.1)).collect();
    let mut out = Layout { line_height, ..Layout::default() };
    for (n, (l, (start, para, end))) in lines.into_iter().zip(spans).enumerate() {
        let baseline = (asc + n as f32 * line_height).round();
        // Width up to the end of the last non-space glyph.
        let width = l.iter().rev().find(|g| !g.3).map_or(0.0, |g| g.1 + font.advance(g.0) as f32 * scale);
        out.width = out.width.max(width);
        // A line that goes on in the next ends before its last space, or (a word cut in two) before its last glyph.
        let more = l.last().map(|g| g.2).filter(|_| wraps.get(n) == Some(&true));
        let stop = more.unwrap_or(para);
        let glyphs = l.into_iter().map(|(id, x, cluster, _)| Glyph { id, x, y: baseline, cluster }).collect();
        out.lines.push(Line { glyphs, width, baseline, start, stop, end });
    }
    out.height =
        if out.lines.is_empty() { 0.0 } else { (asc + desc + (out.lines.len() - 1) as f32 * line_height).ceil() };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_stands_where_a_finger_finds_it() {
        let font = Font::new(include_bytes!("../../../../data/fonts/inter/Inter-Regular.ttf").to_vec()).unwrap();
        let text = "one two three\n\nfour é ";
        let wide = layout(&font, text, 16.0, 60.0);
        assert!(wide.lines.len() >= 5);
        assert_eq!((wide.lines[0].start, wide.caret(0)), (0, (0, 0.0)));
        for (at, _) in text.char_indices().chain([(text.len(), ' ')]) {
            let (n, x) = wide.caret(at);
            let y = (n as f32 + 0.5) * wide.line_height;
            assert_eq!(wide.at(x, y), at, "byte {at} at line {n}, {x}");
        }
        // The empty line between is a place of its own; beyond every edge is the nearest.
        let empty = text.find("\n\n").unwrap() + 1;
        assert_eq!(wide.caret(empty).1, 0.0);
        assert_eq!((wide.at(-9.0, -9.0), wide.at(999.0, 9999.0)), (0, text.len()));
        for t in ["", "\n", "a", "waaaaaaaaaaaaaaaaaaaaaaaaaaaaay", " ", "a\n"] {
            let l = layout(&font, t, 16.0, 40.0);
            for x in 0..12 {
                for y in 0..9 {
                    assert!(t.is_char_boundary(l.at(x as f32 * 5.0, y as f32 * 7.0)));
                }
            }
            assert_eq!(l.caret(t.len()).0, l.lines.len() - 1);
        }
    }

    #[test]
    fn a_long_text_is_set_as_its_paragraphs_are_alone() {
        let font = Font::new(include_bytes!("../../../../data/fonts/inter/Inter-Regular.ttf").to_vec()).unwrap();
        // Every letter the font has pairs for, in an order that fills and empties the memory.
        let mut n = 7u32;
        let mut any = || {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            char::from_u32(32 + (n >> 16) % 600).unwrap_or(' ')
        };
        let paras: Vec<String> = (0..90).map(|_| (0..60).map(|_| any()).collect()).collect();
        let long = layout(&font, &paras.join("\n"), 17.0, 300.0);
        let mut lines = long.lines.iter();
        for p in &paras {
            assert!(p.len() < LONG);
            for l in layout(&font, p, 17.0, 300.0).lines {
                let same = lines.next().unwrap();
                assert_eq!((l.width, l.end, l.glyphs.len()), (same.width, same.end, same.glyphs.len()));
                assert!(l.glyphs.iter().zip(&same.glyphs).all(|(a, b)| (a.id, a.x) == (b.id, b.x)));
            }
        }
        assert!(lines.next().is_none());
    }

    #[test]
    fn a_word_fits_in_its_own_width_after_padding_was_added_and_taken_off() {
        let f = Font::new(include_bytes!("../../../../data/fonts/inter/Inter-SemiBold.ttf").to_vec()).unwrap();
        for i in 0..2000 {
            let (size, pad) = (10.0 + i as f32 * 0.013, 31.5 + i as f32 * 0.37);
            for word in ["Home", "Done", "Pin", "+ List"] {
                let w = layout(&f, word, size, f32::INFINITY).width;
                assert_eq!(layout(&f, word, size, w + pad + pad - pad - pad).lines.len(), 1, "{word} {size}");
            }
        }
    }
}
