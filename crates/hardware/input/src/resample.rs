//! Touch resampling to the frame time (D27): the panel reports at its own rate (60-240 Hz), not in step with
//! vsync, so a frame drawn from the latest raw sample is drawn from a position of uneven age: a finger moving
//! evenly shows as uneven steps. Each frame instead takes the finger where it is at the frame's own time:
//! between the two newest samples, or a little past the newest (at most [`MAX_PREDICTION_NS`]) along their line.
//! A finger that stops sends nothing more: once nothing came for [`REST_NS`], a position past the newest sample
//! is taken back to that sample, so nothing stays where the finger never was.

use crate::decode::Point;
use crate::steady::Steady;

/// The longest step past the newest sample; further out, a guess overshoots a finger that turns or stops.
pub const MAX_PREDICTION_NS: u64 = 8_000_000;

/// How long before the frame's time its fingers are taken: more frames then find a report on either side of that time and
/// have to guess less. On a real finger's recorded path (reports every 8.3 ms, BENCH.md) this halves the steps that are
/// far off, for 3 ms more behind it.
const BEFORE_NS: u64 = 4_000_000;

/// No sample for this long: the finger rests where the newest sample has it (a moving finger is reported at
/// 60 Hz or more).
pub const REST_NS: u64 = 40_000_000;

/// So many late reports in a row are the panel's rate, not a finger that pauses.
const SLOWER: u32 = 6;

#[derive(Default)]
pub struct Resampler {
    /// The two newest touch frames: (time, points).
    prev: Option<(u64, Vec<Point>)>,
    last: Option<(u64, Vec<Point>)>,
    /// The time of the positions the last frame got (0: none since the fingers changed).
    given: u64,
    /// Those positions lay past the newest sample.
    ahead: bool,
    /// How far apart the panel's reports are (ns, a running mean; 0 before the second).
    every: u64,
    /// Reports in a row that came much later than that.
    longer: u32,
    /// Evens out what the panel reports unevenly, before a frame takes its position from it.
    steady: Steady,
}

impl Resampler {
    /// Display pixels per unit: the sizes a finger feels, on this screen.
    pub fn set_unit(&mut self, unit: f32) {
        self.steady.set_unit(unit);
    }

    /// A move of the fingers that are down (the same fingers as before: a finger going down or lifting is given
    /// to the toolkit as it is, after [`Resampler::flush`]).
    pub fn push(&mut self, time_ns: u64, mut points: Vec<Point>) {
        self.steady.feed(time_ns, &mut points);
        // A panel holds back a finger that pauses or turns (33 to 58 ms on one that reports every 8): such a gap says
        // nothing of its rate, or a finger that starts off again would be followed late. A rate that did change comes
        // again and again.
        if let Some(gap) =
            self.last.as_ref().map(|(t, _)| time_ns.saturating_sub(*t)).filter(|g| (1..REST_NS).contains(g))
        {
            let longer = self.every > 0 && gap > self.every + self.every / 2;
            self.longer = if longer { self.longer.saturating_add(1) } else { 0 };
            if self.every == 0 || self.longer >= SLOWER {
                (self.every, self.longer) = (gap, 0);
            } else if !longer {
                self.every = (self.every * 7 + gap) / 8;
            }
        }
        self.prev = self.last.take();
        self.last = Some((time_ns, points));
    }

    /// The fingers after a change, given to the toolkit as they are: where the next moves start from.
    pub fn start(&mut self, time_ns: u64, points: Vec<Point>) {
        let mut steady = std::mem::take(&mut self.steady);
        steady.start(time_ns, &points);
        *self = Resampler {
            last: Some((time_ns, points)),
            given: time_ns,
            steady,
            every: self.every,
            ..Resampler::default()
        };
    }

    /// How far apart the panel's reports are (ns); 0 while not known.
    pub fn every_ns(&self) -> u64 {
        self.every
    }

    /// The fingers at the frame that starts at `frame_ns`, and the time they are there: None when they are
    /// where the last frame had them.
    pub fn frame(&mut self, frame_ns: u64) -> Option<(u64, Vec<Point>)> {
        let (t1, p1) = self.last.as_ref()?;
        let t1 = *t1;
        // Along the line of the two newest samples, a little past the newest at most; a finger that sent
        // nothing for a while rests on its newest sample.
        let line = self.prev.as_ref().filter(|(t0, _)| *t0 < t1 && frame_ns.saturating_sub(t1) < REST_NS);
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
        let mut was = std::mem::take(self);
        // The screen's size of a unit stays.
        self.steady = std::mem::take(&mut was.steady);
        self.steady.start(0, &[]);
        self.every = was.every;
        // Pending: the newest sample was not what the last frame got.
        was.last.filter(|(t, _)| was.given != *t)
    }

    /// Whether `points` are the fingers of the newest sample (the same ids): a move, not a change of fingers.
    pub fn same_fingers(&self, points: &[Point]) -> bool {
        self.last.as_ref().is_some_and(|(_, p)| {
            !points.is_empty() && p.len() == points.len() && p.iter().zip(points).all(|(a, b)| a.id == b.id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f32) -> Vec<Point> {
        vec![Point { id: 1, x, y: 0.0, pressure: 1.0 }]
    }
    const MS: u64 = 1_000_000;

    #[test]
    fn a_frame_takes_the_finger_at_its_own_time() {
        let mut r = Resampler::default();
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
        let mut r = Resampler::default();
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
        let mut r = Resampler::default();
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
        let mut r = Resampler::default();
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
        let mut r = Resampler::default();
        r.start(100 * MS, pt(0.0));
        r.push(108 * MS, pt(80.0));
        // A frame whose time is before the newest sample: between the two, and never back after that.
        assert_eq!(r.frame(104 * MS + BEFORE_NS), Some((104 * MS, pt(40.0))));
        assert!(r.frame(103 * MS + BEFORE_NS).is_none());
    }

    #[test]
    fn a_change_of_fingers_gives_the_pending_sample_and_starts_afresh() {
        let mut r = Resampler::default();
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
}
