//! Exact-area-coverage rasterizing (D31). Every edge of the outline adds, to the cells it crosses, the signed area
//! between it and the cell's right side; a running sum along each row then gives each pixel the share of its
//! square the shape covers (non-zero winding, clamped). Curves are flattened finely enough (< 1/20 px off) that
//! the error is below what 8-bit coverage can show.

use crate::font::{Font, Outline};

/// One channel of coverage, rows top first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    /// Where the bitmap's top-left corner sits from the glyph origin (pen position on the baseline), pixels, y down.
    pub left: i32,
    pub top: i32,
    pub data: Vec<u8>,
}

/// The coverage accumulator of a `w` x `h` bitmap.
pub struct Raster {
    w: usize,
    h: usize,
    acc: Vec<f32>,
}

impl Raster {
    pub fn new(w: usize, h: usize) -> Raster {
        // Two spare cells: an edge on the right border of the last row writes up to two past its end (cells past a
        // row's end are the next row's start, where a closed shape's row sum is back at 0). Rounded up to whole
        // groups of 16 for the NEON running sum, which reads and writes whole groups.
        Raster { w, h, acc: vec![0.0; (w * h + 2).next_multiple_of(16)] }
    }

    /// Adds an edge, pixel coordinates (y down). Parts outside the bitmap are clamped onto its sides.
    pub fn line(&mut self, p0: (f32, f32), p1: (f32, f32)) {
        self.lines(&[[p0.0, p0.1], [p1.0, p1.1]]);
    }

    /// Adds the edges from each point to the next: NEON on arm64 (D129), else [`Raster::lines_ref`].
    pub fn lines(&mut self, pts: &[[f32; 2]]) {
        #[cfg(target_arch = "aarch64")]
        {
            // The farthest cell: the last row's start, (h - 1) * w, plus a column of at most w, plus one.
            let last = self.w.checked_mul(self.h).and_then(|n| n.checked_add(1));
            let fits = last.is_some_and(|l| l < self.acc.len());
            // (Up to 65535 a side is a whole number in an f32, so holding x to it holds the column to it.)
            if fits && self.h > 0 && self.w <= 0xFFFF && self.h <= 0xFFFF && pts.len() >= 2 {
                let (w, h) = (self.w as f32, self.h as f32);
                // SAFETY: `pts` holds `pts.len()` pairs of floats, at least 2, and only those are read. The
                // assembly holds every x to 0..=w and every y to 0..=h right before it makes a column or a row of
                // it (what is no number becomes 0), so the cells it reads and writes are at most
                // `(h - 1) * w + w + 1`, which was just checked against `acc`.
                unsafe {
                    lumen_text_edges_neon(
                        pts.as_ptr() as usize,
                        pts.len(),
                        self.acc.as_mut_ptr() as usize,
                        self.w,
                        w,
                        h,
                    );
                }
                return;
            }
        }
        self.lines_ref(pts);
    }

    /// The reference for [`Raster::lines`].
    fn lines_ref(&mut self, pts: &[[f32; 2]]) {
        for (a, b) in pts.iter().zip(pts.iter().skip(1)) {
            self.line_ref(*a, *b);
        }
    }

    fn line_ref(&mut self, p0: [f32; 2], p1: [f32; 2]) {
        let (w, h) = (self.w as f32, self.h as f32);
        // (Not `clamp`: what is no number becomes 0 here.)
        let hold = |p: [f32; 2]| (p[0].max(0.0).min(w), p[1].max(0.0).min(h));
        let (p0, p1) = (hold(p0), hold(p1));
        if p0.1 == p1.1 {
            return;
        }
        let (dir, a, b) = if p0.1 < p1.1 { (1.0, p0, p1) } else { (-1.0, p1, p0) };
        let dxdy = (b.0 - a.0) / (b.1 - a.1);
        let mut x = a.0;
        let y_end = (b.1.ceil() as usize).min(self.h);
        for y in a.1 as usize..y_end {
            // This row and the two spare cells past it (the next row's start, or the spares at the end).
            let Some(cells) = self.acc.get_mut(y * self.w..) else { return };
            let dy = (y as f32 + 1.0).min(b.1) - (y as f32).max(a.1);
            let xnext = (x + dxdy * dy).max(0.0).min(w);
            let d = dy * dir;
            let (x0, x1) = if x < xnext { (x, xnext) } else { (xnext, x) };
            let x0f = x0.floor();
            let x0i = x0f as usize;
            let x1c = x1.ceil();
            let x1i = x1c as usize;
            // Columns are clamped onto the bitmap, so every cell below is inside `cells`; `add` checks anyway.
            if x1i <= x0i + 1 {
                // Within one column: the area right of the edge's mean x in this cell, the rest to the next.
                let k = d * ((x + xnext) * 0.5 - x0f);
                add(cells, x0i, d - k);
                add(cells, x0i + 1, k);
            } else {
                // Across columns: a triangle in the first, trapezoids in between, the remainder in the last.
                let s = 1.0 / (x1 - x0);
                let fx0 = x0 - x0f;
                let a0 = 0.5 * s * (1.0 - fx0) * (1.0 - fx0);
                let fx1 = x1 - x1c + 1.0;
                let am = 0.5 * s * fx1 * fx1;
                add(cells, x0i, d * a0);
                if x1i == x0i + 2 {
                    add(cells, x0i + 1, d * (1.0 - a0 - am));
                } else {
                    let a1 = s * (1.5 - fx0);
                    add(cells, x0i + 1, d * (a1 - a0));
                    for c in cells.get_mut(x0i + 2..x1i - 1).into_iter().flatten() {
                        *c += d * s;
                    }
                    let a2 = a1 + (x1i - x0i - 3) as f32 * s;
                    add(cells, x1i - 1, d * (1.0 - a2 - am));
                }
                add(cells, x1i, d * am);
            }
            x = xnext;
        }
    }

    /// Adds a quadratic curve, flattened into lines.
    pub fn quad(&mut self, p0: (f32, f32), c: (f32, f32), p1: (f32, f32)) {
        let curve = [p0.0, p0.1, c.0, c.1, p1.0, p1.1];
        let n = chords(&curve);
        let mut pts = [[p0.0, p0.1]; MOST_CHORDS + 1];
        if let Some(to) = pts.get_mut(1..=n.next_multiple_of(4)) {
            along(&curve, 1.0 / n as f32, to);
        }
        if let Some(end) = pts.get_mut(n) {
            *end = [p1.0, p1.1];
        }
        self.lines(pts.get(..=n).unwrap_or_default());
    }

    /// The coverage, 0..=255 per pixel.
    pub fn finish(self) -> Vec<u8> {
        let n = self.w * self.h;
        let mut out = vec![0u8; self.acc.len()];
        coverage(&self.acc, &mut out);
        out.truncate(n);
        out
    }
}

/// Lines a curve is drawn with at most (whole groups of 4: what [`along`] works in).
const MOST_CHORDS: usize = 64;

/// Lines the quadratic curve (start, control point, end) is drawn with. Flattened into n chords it is off by at
/// most |p0 - 2c + p1| / (8 n^2): kept under 1/20 px.
fn chords([x0, y0, cx, cy, x1, y1]: &[f32; 6]) -> usize {
    let (x, y) = (x0 - 2.0 * cx + x1, y0 - 2.0 * cy + y1);
    let dev = (x * x + y * y).sqrt();
    ((dev * 2.5).sqrt().ceil() as usize).clamp(1, MOST_CHORDS)
}

/// The points of a quadratic curve at t = `step`, 2 `step`, .. into `out` (whole groups of 4; a rest is left as it
/// is): NEON on arm64 (D129), else [`along_ref`].
fn along(curve: &[f32; 6], step: f32, out: &mut [[f32; 2]]) {
    #[cfg(target_arch = "aarch64")]
    {
        let groups = out.len() / 4;
        if groups > 0 {
            // SAFETY: `curve` is six floats, all that is read; `out` holds at least `groups * 4` pairs, all that is
            // written.
            unsafe {
                lumen_text_curve_neon(curve.as_ptr() as usize, out.as_mut_ptr() as usize, groups, step);
            }
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    along_ref(curve, step, out);
}

/// The reference for [`along`].
#[cfg_attr(target_arch = "aarch64", allow(dead_code))]
fn along_ref(&[x0, y0, cx, cy, x1, y1]: &[f32; 6], step: f32, out: &mut [[f32; 2]]) {
    let whole = out.len() / 4 * 4;
    for (i, p) in out.iter_mut().take(whole).enumerate() {
        let t = (i + 1) as f32 * step;
        let u = 1.0 - t;
        let (a, b, c) = (u * u, 2.0 * u * t, t * t);
        *p = [a * x0 + b * cx + c * x1, a * y0 + b * cy + c * y1];
    }
}

/// The running sum of `acc` as 8-bit coverage into `out` (as long as `acc`): NEON on arm64 (D129), else
/// [`coverage_ref`].
fn coverage(acc: &[f32], out: &mut [u8]) {
    #[cfg(target_arch = "aarch64")]
    {
        let n = acc.len().min(out.len()) & !15;
        if n > 0 {
            // SAFETY: `n` is a whole number of groups of 16, not 0, and both slices hold at least `n` elements; the
            // assembly reads `n` floats from `acc` and writes `n` bytes to `out`, nothing else (D129, NEON is part
            // of every arm64 processor).
            unsafe { lumen_text_coverage_neon(acc.as_ptr() as usize, out.as_mut_ptr() as usize, n) };
        }
        if let (Some(a), Some(o)) = (acc.get(n..), out.get_mut(n..)) {
            // The tail after the last whole group (none from `Raster`, whose length is a multiple of 16), its
            // running sum restarted: only reached by other callers.
            coverage_ref(a, o);
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    coverage_ref(acc, out);
}

/// The hot loops both ways, for the speed audit (dev): `fast` picks the assembly, else the reference.
#[doc(hidden)]
pub fn coverage_for_bench(acc: &[f32], out: &mut [u8], fast: bool) {
    if fast { coverage(acc, out) } else { coverage_ref(acc, out) }
}
#[doc(hidden)]
pub fn lines_for_bench(r: &mut Raster, pts: &[[f32; 2]], fast: bool) {
    if fast { r.lines(pts) } else { r.lines_ref(pts) }
}
#[doc(hidden)]
pub fn curve_for_bench(curve: &[f32; 6], step: f32, out: &mut [[f32; 2]], fast: bool) {
    if fast { along(curve, step, out) } else { along_ref(curve, step, out) }
}

/// The reference for [`coverage`]: one cell at a time. The sum is kept as an integer with 20 bits of fraction, so it
/// is the same in whatever order it is added.
fn coverage_ref(acc: &[f32], out: &mut [u8]) {
    let mut sum = 0i32;
    for (a, o) in acc.iter().zip(out) {
        sum = sum.wrapping_add((a * (1 << 20) as f32) as i32);
        let v = sum.unsigned_abs().min(1 << 20) * 255;
        *o = (((v >> 16) + 8) >> 4) as u8;
    }
}

/// Adds `v` to cell `i` (a cell past the accumulator is left out: it cannot be one of the bitmap's).
#[inline(always)]
fn add(cells: &mut [f32], i: usize, v: f32) {
    if let Some(c) = cells.get_mut(i) {
        *c += v;
    }
}

/// Font units to bitmap pixels: scale, flip y, shift. A contour is gathered as one run of points, so its edges are
/// added in one go.
struct Place<'a> {
    r: &'a mut Raster,
    scale: f32,
    dx: f32,
    dy: f32,
    pts: Vec<[f32; 2]>,
}

impl Place<'_> {
    fn p(&self, x: f32, y: f32) -> [f32; 2] {
        [x * self.scale + self.dx, self.dy - y * self.scale]
    }
    fn at(&self) -> [f32; 2] {
        self.pts.last().copied().unwrap_or_default()
    }
}

impl Outline for Place<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.pts.push(self.p(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pts.push(self.p(x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let ([x0, y0], [cx, cy], end) = (self.at(), self.p(cx, cy), self.p(x, y));
        let curve = [x0, y0, cx, cy, end[0], end[1]];
        let n = chords(&curve);
        if n > 1 {
            let from = self.pts.len();
            self.pts.resize(from + n.next_multiple_of(4), end);
            along(&curve, 1.0 / n as f32, self.pts.get_mut(from..).unwrap_or_default());
            self.pts.truncate(from + n - 1);
        }
        self.pts.push(end);
    }
    fn close(&mut self) {
        if let Some(&start) = self.pts.first() {
            self.pts.push(start);
            self.r.lines(&self.pts);
        }
        self.pts.clear();
    }
}

/// Rasterizes `glyph` at `size` pixels per em, its origin `x_frac` (0..1) of a pixel right of a pixel edge
/// (sub-pixel placement). An empty glyph gives an empty bitmap.
pub fn rasterize(font: &Font, glyph: u16, size: f32, x_frac: f32) -> Bitmap {
    // A variable font's box is only known from its moved points: they are worked out once, and drawn from.
    let moved = font.moved(glyph);
    let b = if let Some(m) = &moved { m.bounds() } else { font.bounds(glyph) };
    let Some([x0, y0, x1, y1]) = b else { return Bitmap::default() };
    let scale = size / font.metrics.units_per_em as f32;
    // One spare pixel each side: antialiasing and composite parts may poke past the stated box.
    let left = ((x0 as f32 * scale + x_frac).floor() as i32).saturating_sub(1);
    let right = ((x1 as f32 * scale + x_frac).ceil() as i32).saturating_add(1);
    let top = ((-(y1 as f32) * scale).floor() as i32).saturating_sub(1);
    let bottom = ((-(y0 as f32) * scale).ceil() as i32).saturating_add(1);
    // The size is the caller's (an app's text may ask for any): the casts above stop at the ends of i32, so the
    // differences are taken without overflow, and a bitmap past the limit is not made.
    let (w, h) = (right.saturating_sub(left).max(0) as usize, bottom.saturating_sub(top).max(0) as usize);
    if w == 0 || h == 0 || w.saturating_mul(h) > 4096 * 4096 {
        return Bitmap::default();
    }
    let mut r = Raster::new(w, h);
    let mut place = Place { r: &mut r, scale, dx: x_frac - left as f32, dy: -top as f32, pts: Vec::with_capacity(256) };
    match &moved {
        Some(m) => m.replay(&mut place),
        None => {
            font.outline(glyph, &mut place);
        }
    }
    // (A contour that a broken font left open.)
    place.close();
    Bitmap { width: w, height: h, left, top, data: r.finish() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every assembly file of the system (`crates/*/*/src/neon/*.S`) keeps the rules that make it safe to call as
    /// a plain function: it never touches the stack or a register its caller expects to keep (x18 to x30, the
    /// low halves of v8 to v15), it calls nothing, and it returns once, at its end.
    #[test]
    fn assembly_files_keep_the_leaf_contract() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = vec![];
        let groups = std::fs::read_dir(crates).unwrap().flatten();
        for c in groups.flat_map(|g| std::fs::read_dir(g.path()).into_iter().flatten().flatten()) {
            let dir = c.path().join("src/neon");
            files.extend(std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()));
        }
        files.retain(|p| p.extension().is_some_and(|e| e == "S"));
        assert!(files.len() >= 5, "the assembly files are found: {files:?}");
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            let code: Vec<&str> = text.lines().map(|l| l.split("//").next().unwrap_or("").trim()).collect();
            let code: Vec<&str> = code.into_iter().filter(|l| !l.is_empty()).collect();
            assert_eq!(code.last(), Some(&"ret"), "{}: ends by returning", f.display());
            assert_eq!(code.iter().filter(|l| **l == "ret").count(), 1, "{}: one return", f.display());
            for line in code.iter().filter(|l| !l.starts_with('.') && !l.ends_with(':')) {
                let op = line.split_whitespace().next().unwrap_or("");
                let calls = ["bl", "blr", "br", "svc", "hvc", "smc", "brk"].contains(&op);
                assert!(!calls, "{}: `{line}` leaves the function", f.display());
                let words = line.split(|c: char| !c.is_ascii_alphanumeric());
                for w in words.filter(|w| !w.is_empty()) {
                    let (kind, number) = w.split_at(1);
                    let Ok(n) = number.parse::<u32>() else {
                        assert!(!["sp", "wsp", "lr", "fp"].contains(&w), "{}: `{line}` uses {w}", f.display());
                        continue;
                    };
                    let kept = match kind {
                        "x" | "w" => (18..=30).contains(&n),
                        "v" | "q" | "d" | "s" | "h" | "b" => (8..=15).contains(&n),
                        _ => false,
                    };
                    assert!(!kept, "{}: `{line}` uses {w}, which the caller keeps", f.display());
                }
            }
        }
    }

    fn random() -> impl FnMut() -> u64 {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        }
    }

    /// D129: the NEON running sum gives the reference's coverage to the bit, on random cells, broken cells (NaN,
    /// infinities, huge values) and every length.
    #[test]
    fn coverage_matches_the_reference_on_random_and_broken_cells() {
        let mut rnd = random();
        for len in [16usize, 32, 48, 64, 1008, 4096] {
            for round in 0..20 {
                let acc: Vec<f32> = (0..len)
                    .map(|_| match (round, rnd() % 50) {
                        (0, 0) => f32::NAN,
                        (0, 1) => f32::INFINITY,
                        (0, 2) => -1e30,
                        _ => (rnd() % 2001) as f32 / 1000.0 - 1.0,
                    })
                    .collect();
                let (mut fast, mut slow) = (vec![0u8; len], vec![0u8; len]);
                coverage(&acc, &mut fast);
                coverage_ref(&acc, &mut slow);
                assert_eq!(fast, slow, "len {len} round {round}");
            }
        }
        // Lengths that are not whole groups take the reference for the tail.
        let acc = [0.25f32; 23];
        let (mut fast, mut slow) = ([0u8; 23], [0u8; 23]);
        coverage(&acc, &mut fast);
        coverage_ref(&acc, &mut slow);
        assert_eq!(fast[..16], slow[..16]);
        #[cfg(target_arch = "aarch64")]
        assert_eq!(fast[16..], slow[..7]);
    }

    /// D129: the edges and the curves in NEON leave the reference's cells to the bit: random shapes, flat and steep
    /// lines, points far outside and points that are no number; and no cell past the
    /// raster's own is touched.
    #[test]
    fn edges_and_curves_match_the_reference_on_random_and_broken_points() {
        let mut rnd = random();
        for (w, h) in [(1usize, 1usize), (3, 2), (16, 16), (40, 7), (5, 90), (130, 64)] {
            for round in 0..60 {
                let mut val = |side: usize| {
                    let v = (rnd() % 100_001) as f32 / 100_000.0 * side as f32;
                    match (round % 4, rnd() % 12) {
                        (0, 0) => f32::NAN,
                        (0, 1) => f32::INFINITY,
                        (0, 2) => -1e30,
                        (0, 3) => f32::MIN_POSITIVE / 8.0,
                        (1, _) => v * 3.0 - side as f32,
                        (2, 0..4) => v.round(),
                        _ => v,
                    }
                };
                let pts: Vec<[f32; 2]> = (0..40).map(|_| [val(w), val(h)]).collect();
                let (mut fast, mut slow) = (Raster::new(w, h), Raster::new(w, h));
                fast.lines(&pts);
                slow.lines_ref(&pts);
                let bits = |r: &Raster| r.acc.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
                assert_eq!(bits(&fast), bits(&slow), "{w}x{h} round {round}");
                assert!(fast.acc[w * h + 2..].iter().all(|v| *v == 0.0), "{w}x{h} round {round}: past the end");

                let curve = [val(w), val(h), val(w), val(h), val(w), val(h)];
                let n = 4 * (1 + round % 16);
                let (mut fast, mut slow) = (vec![[7.0f32; 2]; n + 3], vec![[7.0f32; 2]; n + 3]);
                along(&curve, 1.0 / n as f32, &mut fast);
                along_ref(&curve, 1.0 / n as f32, &mut slow);
                let bits = |v: &[[f32; 2]]| -> Vec<u32> {
                    // A NaN is a NaN whatever its bits.
                    v.iter().flatten().map(|f| if f.is_nan() { 1 } else { f.to_bits() }).collect()
                };
                assert_eq!(bits(&fast), bits(&slow), "curve, round {round}");
            }
        }
        // Too few points make no edge.
        let mut r = Raster::new(4, 4);
        r.lines(&[]);
        r.lines(&[[1.0, 1.0]]);
        assert!(r.acc.iter().all(|v| *v == 0.0));
    }

    fn rect(r: &mut Raster, x0: f32, y0: f32, x1: f32, y1: f32) {
        r.line((x0, y0), (x1, y0));
        r.line((x1, y0), (x1, y1));
        r.line((x1, y1), (x0, y1));
        r.line((x0, y1), (x0, y0));
    }

    #[test]
    fn a_pixel_aligned_square_is_solid() {
        let mut r = Raster::new(4, 4);
        rect(&mut r, 1.0, 1.0, 3.0, 3.0);
        let px = r.finish();
        #[rustfmt::skip]
        assert_eq!(px, [0, 0, 0, 0,  0, 255, 255, 0,  0, 255, 255, 0,  0, 0, 0, 0]);
    }

    #[test]
    fn coverage_is_the_covered_area() {
        // A square from 0.5 to 2.5: edge pixels half covered, corners a quarter.
        let mut r = Raster::new(3, 3);
        rect(&mut r, 0.5, 0.5, 2.5, 2.5);
        let px = r.finish();
        assert_eq!(px[0], 64, "corner: 1/4");
        assert_eq!(px[1], 128, "edge: 1/2");
        assert_eq!(px[4], 255, "inside");
        // A triangle (0,0) (2,0) (0,2): the diagonal pixels are half covered.
        let mut r = Raster::new(2, 2);
        r.line((0.0, 0.0), (2.0, 0.0));
        r.line((2.0, 0.0), (0.0, 2.0));
        r.line((0.0, 2.0), (0.0, 0.0));
        let px = r.finish();
        assert_eq!(px, [255, 128, 128, 0]);
        // Winding either way gives the same coverage.
        let mut r = Raster::new(3, 3);
        r.line((0.5, 0.5), (0.5, 2.5));
        r.line((0.5, 2.5), (2.5, 2.5));
        r.line((2.5, 2.5), (2.5, 0.5));
        r.line((2.5, 0.5), (0.5, 0.5));
        assert_eq!(r.finish()[0], 64);
    }

    #[test]
    fn a_circle_has_its_area() {
        let mut r = Raster::new(40, 40);
        let (cx, cy, rad) = (20.0f32, 20.0f32, 15.0f32);
        let n = 720;
        for i in 0..n {
            let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
            r.line((cx + rad * a0.cos(), cy + rad * a0.sin()), (cx + rad * a1.cos(), cy + rad * a1.sin()));
        }
        let area: f32 = r.finish().iter().map(|&v| v as f32 / 255.0).sum();
        let want = std::f32::consts::PI * rad * rad;
        assert!((area - want).abs() < want * 0.002, "{area} vs {want}");
    }

    #[test]
    fn edges_outside_are_clamped_not_crashing() {
        let mut r = Raster::new(4, 4);
        rect(&mut r, -3.0, -3.0, 9.0, 9.0);
        assert!(r.finish().iter().all(|&v| v == 255));
    }
}

#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(include_str!("neon/coverage.S"), options(raw));
#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(include_str!("neon/edges.S"), options(raw));
#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(include_str!("neon/curve.S"), options(raw));
#[cfg(target_arch = "aarch64")]
unsafe extern "C" {
    fn lumen_text_coverage_neon(acc: usize, out: usize, n: usize);
    fn lumen_text_edges_neon(pts: usize, n: usize, acc: usize, row: usize, w: f32, h: f32);
    fn lumen_text_curve_neon(curve: usize, out: usize, groups: usize, step: f32);
}
