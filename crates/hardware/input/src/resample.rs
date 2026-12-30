//! Touch resampling to the frame time (D27): the panel reports at its own rate (60-240 Hz), not in step with
//! vsync, so a frame drawn from the latest raw sample is drawn from a position of uneven age: a finger moving
//! evenly shows as uneven steps. Each frame instead takes the finger where it is at the frame's own time.
//!
//! On a panel that reports evenly that is between the two newest samples, or a little past the newest (at most
//! [`MAX_PREDICTION_NS`]) along their line. A finger that stops sends nothing more: once nothing came for [`REST_NS`],
//! a position past the newest sample is taken back to that sample, so nothing stays where the finger never was.
//!
//! On a panel that reports in fits ([`crate::steady`]) it is the mean of the finger's path over [`HALF_NS`] either side
//! of that time: about as long as such a panel takes from one catch-up to the next, so what it holds back and what it
//! catches up with cancel out. A mean of where the finger was never overshoots, and comes to rest where the finger does.

use crate::decode::Point;
use crate::steady::Steady;
use std::collections::VecDeque;

/// The longest step past the newest sample; further out, a guess overshoots a finger that turns or stops.
pub const MAX_PREDICTION_NS: u64 = 8_000_000;

/// How long before the frame's time its fingers are taken: more frames then find a report on either side of that time and
/// have to guess less.
const BEFORE_NS: u64 = 4_000_000;

/// On a panel that reports in fits: how far either side of its time a finger's path is averaged. That time is this and one
/// report of the panel before the frame's ([`Resampler::before`]), so the path is known to the end of the mean. A mean that
/// reaches past the newest report takes the finger to rest there, for a part that changes with the report's age: a finger
/// moving evenly then shows up to 3 pixels off, frame by frame (BENCH.md, "The mean of a path not yet known").
const HALF_NS: u64 = 34_000_000;
/// A panel's reports are taken to be this far apart until it is known (120 Hz).
const EVERY_NS: u64 = 8_333_000;

/// No sample for this long: the finger rests where the newest sample has it (a moving finger is reported at
/// 60 Hz or more).
pub const REST_NS: u64 = 40_000_000;

/// So many late reports in a row are the panel's rate, not a finger that pauses.
const SLOWER: u32 = 6;

/// Reports kept: those a mean can reach, at 480 Hz and some spare.
const KEPT: usize = 64;

/// Panels whose ways are remembered at most (a phone has one or two, and `lum`'s fingers are one).
const PANELS: usize = 8;

#[derive(Default)]
pub struct Resampler {
    /// The device the fingers are on, and what is known of the others: how evenly each reports, and how often. Every one is
    /// followed its own way: with one memory for all, injected fingers, which are even, made the real panel count as even.
    device: u16,
    others: Vec<(u16, Steady, u64)>,
    unit: f32,
    /// The newest touch frames, newest last: (time, points).
    seen: VecDeque<(u64, Vec<Point>)>,
    /// The time of the positions the last frame got (0: none since the fingers changed).
    given: u64,
    /// Those positions lay past the newest sample.
    ahead: bool,
    /// How far apart the panel's reports are (ns, a running mean; 0 before the second).
    every: u64,
    /// Reports in a row that came much later than that.
    longer: u32,
    /// How evenly the panel reports, and what it said when these fingers went down: a finger is followed one way from
    /// going down to lifting.
    steady: Steady,
    fits: bool,
    /// How far apart its reports were when these fingers went down (a changed one would make a step of its own).
    apart: u64,
}

impl Resampler {
    /// Display pixels per unit: the sizes a finger feels, on this screen.
    pub fn set_unit(&mut self, unit: f32) {
        self.unit = unit;
        self.steady.set_unit(unit);
    }

    /// Whether the fingers are on `device`.
    pub fn is_on(&self, device: u16) -> bool {
        device == self.device
    }

    /// The next touch is on `device`. False if the last one was on another: its fingers are no longer followed.
    pub fn on(&mut self, device: u16) -> bool {
        if device == self.device {
            return true;
        }
        let mut new = Steady::default();
        new.set_unit(self.unit);
        let (steady, every) = match self.others.iter().position(|o| o.0 == device) {
            Some(i) => {
                let o = self.others.swap_remove(i);
                (o.1, o.2)
            }
            None => (new, 0),
        };
        if self.others.len() >= PANELS {
            self.others.remove(0);
        }
        self.others.push((self.device, std::mem::replace(&mut self.steady, steady), self.every));
        (self.device, self.every, self.longer) = (device, every, 0);
        false
    }

    /// A move of the fingers that are down (the same fingers as before: a finger going down or lifting is given
    /// to the toolkit as it is, after [`Resampler::flush`]).
    pub fn push(&mut self, time_ns: u64, points: Vec<Point>) {
        let newest = self.seen.back().map(|(t, _)| *t);
        // Times run forwards, and a position is a number: a report that says otherwise says nothing.
        if newest.is_some_and(|t| time_ns <= t) || points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return;
        }
        self.steady.feed(time_ns, &points);
        // A panel holds back a finger that pauses or turns (33 to 58 ms on one that reports every 8): such a gap says
        // nothing of its rate, or a finger that starts off again would be followed late. A rate that did change comes
        // again and again.
        if let Some(gap) = newest.map(|t| time_ns.saturating_sub(t)).filter(|g| (1..REST_NS).contains(g)) {
            let longer = self.every > 0 && gap > self.every + self.every / 2;
            self.longer = if longer { self.longer.saturating_add(1) } else { 0 };
            if self.every == 0 || self.longer >= SLOWER {
                (self.every, self.longer) = (gap, 0);
            } else if !longer {
                self.every = (self.every * 7 + gap) / 8;
            }
        }
        self.seen.push_back((time_ns, points));
        if self.seen.len() > KEPT {
            self.seen.pop_front();
        }
    }

    /// The fingers after a change, given to the toolkit as they are: where the next moves start from.
    pub fn start(&mut self, time_ns: u64, points: Vec<Point>) {
        self.steady.start(time_ns, &points);
        self.fits = self.steady.fits();
        self.apart = if self.every > 0 { self.every.min(REST_NS / 2) } else { EVERY_NS };
        self.seen.clear();
        self.seen.push_back((time_ns, points));
        (self.given, self.ahead, self.longer) = (time_ns, false, 0);
    }

    /// How far apart the panel's reports are (ns); 0 while not known.
    pub fn every_ns(&self) -> u64 {
        self.every
    }

    /// Whether these fingers are followed as on a panel that reports in fits.
    pub fn fits(&self) -> bool {
        self.fits
    }

    /// Whether the position given last is still on its way to where the fingers are: frames are due though no report
    /// comes.
    pub fn moving(&self) -> bool {
        self.fits
            && self.seen.len() > 1
            && self.seen.back().is_some_and(|(t, _)| self.given < t.saturating_add(HALF_NS))
    }

    /// The fingers at the frame that starts at `frame_ns`, and the time they are there: None when they are
    /// where the last frame had them.
    pub fn frame(&mut self, frame_ns: u64) -> Option<(u64, Vec<Point>)> {
        if self.fits { self.mean(frame_ns) } else { self.between(frame_ns) }
    }

    /// How long before the frame's time the middle of the mean is.
    fn before(&self) -> u64 {
        HALF_NS + self.apart
    }

    /// The mean of the path around a time a little before the frame's.
    fn mean(&mut self, frame_ns: u64) -> Option<(u64, Vec<Point>)> {
        if !self.moving() {
            return None;
        }
        // (Never before what a frame has had already.)
        let at = frame_ns.saturating_sub(self.before());
        if at <= self.given {
            return None;
        }
        let (from, to) = (at.saturating_sub(HALF_NS), at.saturating_add(HALF_NS));
        // Reports the path from `from` on no longer needs.
        while self.seen.get(1).is_some_and(|(t, _)| *t <= from) {
            self.seen.pop_front();
        }
        let points = self.seen.back()?.1.iter().map(|q| mean_of(&self.seen, q, from, to)).collect();
        self.given = at;
        Some((at, points))
    }

    /// Between the two newest samples, or a little past them.
    fn between(&mut self, frame_ns: u64) -> Option<(u64, Vec<Point>)> {
        let (t1, p1) = self.seen.back()?;
        let t1 = *t1;
        // Along the line of the two newest samples, a little past the newest at most; a finger that sent
        // nothing for a while rests on its newest sample.
        let prev = self.seen.len().checked_sub(2).and_then(|i| self.seen.get(i));
        let line = prev.filter(|(t0, _)| *t0 < t1 && frame_ns.saturating_sub(t1) < REST_NS);
        // A panel that reports further apart than a guess may reach is followed that much later: else the newest report is
        // too old for some frames and not for others, and a finger moving evenly shows as uneven steps.
        let behind = self.every.min(REST_NS / 2).saturating_sub(MAX_PREDICTION_NS).max(BEFORE_NS);
        let target = match line {
            // (Never before what a frame has had already.)
            Some((t0, _)) => {
                frame_ns.saturating_sub(behind).max(self.given).clamp(*t0, t1.saturating_add(MAX_PREDICTION_NS))
            }
            None => t1,
        };
        let rests = line.is_none() && self.ahead;
        if target == self.given && !rests {
            return None;
        }
        let at = match line {
            Some((t0, p0)) => {
                let a = (target.saturating_sub(*t0) as f64 / t1.saturating_sub(*t0).max(1) as f64) as f32;
                p1.iter()
                    .map(|q| match p0.iter().find(|o| o.id == q.id) {
                        Some(o) => Point { x: o.x + (q.x - o.x) * a, y: o.y + (q.y - o.y) * a, ..*q },
                        // A finger without an older sample stays where it is.
                        None => *q,
                    })
                    .collect()
            }
            None => p1.clone(),
        };
        // (Taken back from a guess, the time given moves on: times never run backwards for the toolkit.)
        let time = if rests { frame_ns.max(self.given) } else { target };
        (self.given, self.ahead) = (target, target > t1);
        Some((time, at))
    }

    /// The fingers change (one goes down or lifts): the newest sample not yet given to a frame, as it is, and the
    /// resampler starts afresh (no line is drawn from before the change to after it).
    pub fn flush(&mut self) -> Option<(u64, Vec<Point>)> {
        // Pending: the newest sample was not what the last frame got.
        let last = self.seen.pop_back().filter(|(t, _)| self.given != *t);
        self.seen.clear();
        (self.given, self.ahead, self.longer) = (0, false, 0);
        last
    }

    /// Whether `points` are the fingers of the newest sample (the same ids): a move, not a change of fingers.
    pub fn same_fingers(&self, points: &[Point]) -> bool {
        self.seen.back().is_some_and(|(_, p)| {
            !points.is_empty() && p.len() == points.len() && p.iter().zip(points).all(|(a, b)| a.id == b.id)
        })
    }
}

/// Finger `q`'s mean position from `from` to `to` over the reports: straight between two of them, at rest before the
/// first and after the last.
fn mean_of(seen: &VecDeque<(u64, Vec<Point>)>, q: &Point, from: u64, to: u64) -> Point {
    let find = |points: &[Point]| points.iter().find(|p| p.id == q.id).map_or((q.x, q.y), |p| (p.x, p.y));
    // Sums relative to the newest position: small numbers, exact at rest.
    let (mut x, mut y) = (0.0f64, 0.0f64);
    let mut add = |ns: u64, at: (f32, f32)| {
        x += f64::from(at.0 - q.x) * ns as f64;
        y += f64::from(at.1 - q.y) * ns as f64;
    };
    let mut before: Option<(u64, (f32, f32))> = None;
    for (t, points) in seen {
        let here = find(points);
        match before {
            None => add((*t).min(to).saturating_sub(from), here),
            Some((t0, was)) => {
                let (a, b) = (t0.max(from), (*t).min(to));
                if a < b {
                    // A straight piece's mean is where it is halfway.
                    let half = (a - t0) as f64 + (b - a) as f64 / 2.0;
                    let k = (half / t.saturating_sub(t0).max(1) as f64) as f32;
                    add(b - a, (was.0 + (here.0 - was.0) * k, was.1 + (here.1 - was.1) * k));
                }
            }
        }
        before = Some((*t, here));
    }
    // (After the last report: at `q`, which adds nothing.)
    let all = to.saturating_sub(from).max(1) as f64;
    Point { x: q.x + (x / all) as f32, y: q.y + (y / all) as f32, ..*q }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f32) -> Vec<Point> {
        vec![Point { id: 1, x, y: 0.0, pressure: 1.0 }]
    }
    const MS: u64 = 1_000_000;

    /// A resampler that knows its panel reports evenly.
    fn even() -> Resampler {
        Resampler { steady: Steady::known(false), ..Resampler::default() }
    }

    /// And one on a panel that reports in fits (what is taken of a panel nobody knows yet).
    fn in_fits() -> Resampler {
        Resampler::default()
    }

    /// Steps in pixels from one report to the next, 8.3 ms apart, as the reference phone's panel gave them for a finger
    /// moving evenly at 600 px/s (2026-12-29).
    const FITS: [f32; 4] = [1.0, 1.0, 7.0, 11.0];

    /// Frames of 16.667 ms over `steps`; the position each one shows.
    fn shown(r: &mut Resampler, steps: &[f32]) -> Vec<f32> {
        let (mut t, mut x) = (1_000 * MS, 0.0);
        r.start(t, pt(x));
        let (mut frame, mut at, mut out) = (t + 3 * MS, 0.0, vec![]);
        for d in steps {
            (t, x) = (t + 8_300_000, x + d);
            while frame < t {
                if let Some((_, p)) = r.frame(frame) {
                    at = p[0].x;
                }
                out.push(at);
                frame += 16_667_000;
            }
            r.push(t, pt(x));
        }
        out
    }

    #[test]
    fn a_panel_that_reports_in_fits_shows_an_even_finger_evenly() {
        let steps: Vec<f32> = FITS.iter().cycle().take(200).copied().collect();
        let most = |r: &mut Resampler| {
            let out = shown(r, &steps);
            out[10..].windows(2).map(|w| (w[1] - w[0] - 10.04).abs()).fold(0.0f32, f32::max)
        };
        // Ten pixels a frame: within two and a half, where following the reports is up to eight off.
        assert!(most(&mut even()) > 6.0, "{}", most(&mut even()));
        assert!(most(&mut in_fits()) < 2.6, "{}", most(&mut in_fits()));
    }

    #[test]
    fn an_even_finger_is_even_however_old_its_newest_report_is() {
        // 1.2 px per ms, reported every 8.3 ms; frames that start up to 1.5 ms early or late see one report more or less.
        let mut r = in_fits();
        r.start(0, pt(0.0));
        let (mut next, mut was) = (8_300_000u64, None);
        for i in 6..120u64 {
            let frame = i * 16_750_000;
            let starts = frame - 1_500_000 + i * 7 % 4 * MS;
            while next <= starts {
                r.push(next, pt(next as f32 * 1.2e-6));
                next += 8_300_000;
            }
            let Some((_, p)) = r.frame(frame) else { panic!("it moves") };
            if let Some(w) = was.replace(p[0].x).filter(|_| i > 8) {
                let step: f32 = p[0].x - w;
                assert!((step - 20.1).abs() < 0.3, "frame {i}: {step}");
            }
        }
    }

    #[test]
    fn a_mean_never_passes_the_finger_and_comes_to_rest_on_it() {
        let mut r = in_fits();
        let steps: Vec<f32> = [30.0; 20].into_iter().chain([0.0; 14]).collect();
        let out = shown(&mut r, &steps);
        assert!(out.windows(2).all(|w| w[1] >= w[0]) && out.iter().all(|x| *x <= 600.0), "{out:?}");
        assert_eq!(out.last(), Some(&600.0));
        // With no report after the last move, frames are asked for until the finger is reached, and then no more.
        let mut r = in_fits();
        r.start(100 * MS, pt(0.0));
        assert!(!r.moving() && r.frame(130 * MS).is_none(), "nothing moved");
        r.start(100 * MS, pt(0.0));
        r.push(108 * MS, pt(80.0));
        let (mut frame, mut last) = (110 * MS, 0.0);
        while r.moving() {
            if let Some((_, p)) = r.frame(frame) {
                last = p[0].x;
            }
            frame += 16 * MS;
            assert!(frame < 220 * MS, "comes to an end");
        }
        assert_eq!(last, 80.0);
        assert!(r.frame(frame).is_none());
    }

    #[test]
    fn a_report_that_says_nothing_is_left_out() {
        for mut r in [even(), in_fits()] {
            r.start(100 * MS, pt(0.0));
            r.push(108 * MS, pt(8.0));
            r.push(107 * MS, pt(500.0));
            r.push(116 * MS, pt(f32::NAN));
            r.push(117 * MS, pt(f32::INFINITY));
            assert_eq!(r.flush(), Some((108 * MS, pt(8.0))));
        }
    }

    #[test]
    fn two_fingers_are_averaged_each_for_itself() {
        let two = |a: f32, b: f32| {
            vec![Point { id: 4, x: a, y: 0.0, pressure: 1.0 }, Point { id: 9, x: b, y: a, pressure: 1.0 }]
        };
        let mut r = in_fits();
        r.start(0, two(0.0, 1000.0));
        for i in 1..30u64 {
            r.push(i * 8 * MS, two(i as f32 * 8.0, 1000.0 - i as f32 * 8.0));
        }
        let (t, p) = r.frame(230 * MS).expect("they move");
        let at = t as f32 / 1e6;
        assert!(
            (p[0].x - at).abs() < 1.0 && (p[1].x - (1000.0 - at)).abs() < 1.0 && (p[1].y - at).abs() < 1.0,
            "{p:?}"
        );
    }

    #[test]
    fn a_frame_takes_the_finger_at_its_own_time() {
        let mut r = even();
        assert!(r.frame(50 * MS).is_none(), "no finger yet");
        r.start(100 * MS, pt(0.0));
        assert!(r.frame(101 * MS).is_none(), "given already, as it went down");
        r.push(108 * MS, pt(80.0));
        // A frame that takes the finger 4 ms after the newest sample: half a step further along the line.
        assert_eq!(r.frame(112 * MS + BEFORE_NS), Some((112 * MS, pt(120.0))));
        // The next sample is late (the panel is slower than the screen): the next frame goes on along the
        // line, as far as the limit; nothing is taken back.
        assert_eq!(r.frame(128 * MS + BEFORE_NS), Some((116 * MS, pt(160.0))));
        assert!(r.frame(140 * MS).is_none(), "still at the limit");
        // The finger stopped: after a while without samples it rests on the newest one, once.
        assert_eq!(r.frame(150 * MS), Some((150 * MS, pt(80.0))));
        assert!(r.frame(166 * MS).is_none());
    }

    #[test]
    fn samples_between_frames_give_even_steps() {
        // A finger moving 10 px per ms, reported every 7 ms; frames every 16 ms: each frame has it where it
        // is a fixed time before the frame's own, whatever the age of the newest sample.
        let mut r = even();
        r.start(0, pt(0.0));
        let mut next = 7;
        for frame in (16..200).step_by(16) {
            while next <= frame {
                r.push(next * MS, pt(next as f32 * 10.0));
                next += 7;
            }
            let (t, p) = r.frame(frame * MS).expect("it moved");
            let of = frame * MS - BEFORE_NS;
            assert_eq!(t, of);
            assert!((p[0].x - of as f32 / 1e5).abs() < 0.01, "frame at {frame}: {}", p[0].x);
        }
    }

    #[test]
    fn a_slow_panel_moves_evenly_too() {
        // 10 px per ms, reported at 58 Hz, shown at 60: every frame's step is a frame's length, once the rate is known.
        let mut r = even();
        r.start(0, pt(0.0));
        let (mut next, mut was) = (17_200_000, None);
        for frame in (16_667_000..1_500_000_000u64).step_by(16_667_000) {
            while next <= frame {
                r.push(next, pt(next as f32 / 1e5));
                next += 17_200_000;
            }
            let Some((_, p)) = r.frame(frame) else { continue };
            if let Some(w) = was.filter(|_| frame > 400_000_000) {
                let step: f32 = p[0].x - w;
                assert!((step - 166.67).abs() < 14.0, "frame at {frame}: {step}");
            }
            was = Some(p[0].x);
        }
    }

    #[test]
    fn a_finger_that_pauses_does_not_make_the_panel_slow() {
        // As the reference phone's panel reports it: every 8.3 ms, but 33 to 39 ms apart where a finger turns.
        let mut r = even();
        r.start(0, pt(0.0));
        let mut t = 0;
        for i in 0..200u64 {
            t += if i % 12 == 5 { 33 * MS } else { 8_300_000 };
            r.push(t, pt(i as f32));
            assert_eq!(r.every_ns(), 8_300_000, "report {i}");
        }
        // A panel that really is slower from now on is believed after a few.
        for _ in 0..SLOWER {
            t += 17 * MS;
            r.push(t, pt(0.0));
        }
        assert_eq!(r.every_ns(), 17 * MS);
    }

    #[test]
    fn a_guess_never_goes_back_before_the_newest_sample() {
        let mut r = even();
        r.start(100 * MS, pt(0.0));
        r.push(108 * MS, pt(80.0));
        // A frame whose time is before the newest sample: between the two, and never back after that.
        assert_eq!(r.frame(104 * MS + BEFORE_NS), Some((104 * MS, pt(40.0))));
        assert!(r.frame(103 * MS + BEFORE_NS).is_none());
    }

    #[test]
    fn a_change_of_fingers_gives_the_pending_sample_and_starts_afresh() {
        let mut r = even();
        r.start(100 * MS, pt(0.0));
        assert!(r.same_fingers(&pt(5.0)));
        assert!(!r.same_fingers(&[]), "all lifted");
        let two = vec![Point { id: 1, x: 0.0, y: 0.0, pressure: 1.0 }, Point { id: 2, x: 9.0, y: 0.0, pressure: 1.0 }];
        assert!(!r.same_fingers(&two), "a second finger");
        assert!(r.flush().is_none(), "given as it went down: nothing pending");
        r.start(100 * MS, pt(0.0));
        r.push(108 * MS, pt(80.0));
        assert_eq!(r.flush(), Some((108 * MS, pt(80.0))), "a move no frame took");
        assert!(r.flush().is_none());
        assert!(r.frame(120 * MS).is_none());
        // A frame that went past the newest sample: the sample itself is still to be given at the change.
        r.start(125 * MS, pt(0.0));
        r.push(129 * MS, pt(4.0));
        assert_eq!(r.frame(131 * MS + BEFORE_NS), Some((131 * MS, pt(6.0))));
        assert_eq!(r.flush(), Some((129 * MS, pt(4.0))));
        // A frame exactly on the newest sample: nothing pending.
        r.start(140 * MS, pt(0.0));
        r.push(144 * MS, pt(4.0));
        assert_eq!(r.frame(144 * MS + BEFORE_NS), Some((144 * MS, pt(4.0))));
        assert!(r.flush().is_none());
    }

    #[test]
    fn every_panel_is_followed_its_own_way() {
        // The phone's own panel (3) reports in fits; then even fingers come from another device (5), many of them.
        let mut r = Resampler::default();
        r.set_unit(2.0);
        let mut t = 1_000_000_000;
        let mut swipes = |r: &mut Resampler, device: u16, steps: &[f32], n: usize| {
            for _ in 0..n {
                r.on(device);
                let mut y = 0.0;
                r.start(t, vec![Point { id: 1, x: 0.0, y, pressure: 1.0 }]);
                for d in steps.iter().cycle().take(50) {
                    (t, y) = (t + 8_300_000, y + d);
                    r.push(t, vec![Point { id: 1, x: 0.0, y, pressure: 1.0 }]);
                }
                t += 300_000_000;
            }
            r.fits()
        };
        assert!(swipes(&mut r, 3, &[1.0, 1.0, 7.0, 11.0], 8));
        assert!(!swipes(&mut r, 5, &[5.0, 6.0], 40));
        assert!(swipes(&mut r, 3, &[1.0, 1.0, 7.0, 11.0], 1), "still followed as before");
    }
}
