//! Scrolling (D32 (2) Scroll, (3) motion): where a scroll container's content is, as a function of time, solved
//! exactly like the springs. A finger moves it directly (with rubber-band resistance past either end); released, it
//! glides on with the finger's velocity and slows down exponentially; at an end, a spring takes over with the
//! velocity it hits it at and settles it there.
//!
//! On its way content is where it is, between pixels too; it comes to rest on a whole one, where its letters are sharp.
//! (Shown on whole pixels all the way, slow content went 1, 2, 1, 2 pixels a frame, and the last second of every glide
//! 1, 0, 0, 1: uneven with every frame on time.)

use crate::spring::{Spring, Value};

/// How fast a glide slows: velocity falls by e every `TAU` seconds (0.998 per ms, the usual feel on phones).
const TAU: f64 = 0.4995;
/// The spring at either end: critically damped, about a third of a second.
const EDGE: Spring = Spring { response: 0.4, damping: 1.0 };
/// A glide stops when what is left of it (velocity times TAU) is under this many pixels.
const STOP: f64 = 0.25;
/// Rubber band: past an end, the content follows the finger less and less (0.55: the common constant).
const BAND: f32 = 0.55;

/// How long a glide at `v0` lasts: until what is left of it is under STOP.
fn stop(v0: f64) -> f64 {
    TAU * (v0.abs() * TAU / STOP).max(1.0).ln()
}

#[derive(Clone, Copy, Debug)]
enum Motion {
    Rest(f32),
    /// Under a finger: the position when it went down, and how far it has moved (pixels, content direction).
    Held {
        base: f32,
        moved: f32,
    },
    /// Gliding from `x0` at `v0` since `t0`; past `edge` (if it gets there, at `tc`) the spring takes over.
    Glide {
        x0: f64,
        v0: f64,
        t0: f64,
        edge: Option<(f64, Value)>,
    },
    /// Settling at an end.
    Spring(Value),
}

/// One scroll container's position: 0 shows the content's start, `max` its end.
#[derive(Clone, Copy, Debug)]
pub struct Scroller {
    motion: Motion,
    /// How far it can scroll (content length minus viewport length; at least 0).
    pub max: f32,
    /// The viewport's length along the scrolling direction (the rubber band's scale).
    pub view: f32,
}

impl Default for Scroller {
    fn default() -> Self {
        Scroller { motion: Motion::Rest(0.0), max: 0.0, view: 1.0 }
    }
}

impl Scroller {
    /// Where the content is at `t` (seconds), and its velocity (pixels per second).
    pub fn at(&self, t: f64) -> (f32, f32) {
        match self.motion {
            Motion::Rest(x) => (x, 0.0),
            Motion::Held { base, moved } => (self.band(base + moved), 0.0),
            Motion::Glide { x0, v0, t0, edge } => match edge {
                Some((tc, v)) if t >= tc => v.at(t),
                _ => {
                    // What is left under STOP is not waited for: it is there.
                    if t - t0 >= stop(v0) {
                        return ((x0 + v0 * TAU) as f32, 0.0);
                    }
                    let e = (-(t - t0).max(0.0) / TAU).exp();
                    ((x0 + v0 * TAU * (1.0 - e)) as f32, (v0 * e) as f32)
                }
            },
            Motion::Spring(v) => v.at(t),
        }
    }

    /// Whether it is still moving at `t` (a held one is not: it moves only with the finger).
    pub fn moving(&self, t: f64) -> bool {
        match self.motion {
            Motion::Rest(_) | Motion::Held { .. } => false,
            Motion::Glide { v0, t0, edge, .. } => match edge {
                Some((tc, v)) if t >= tc => !v.settled(t),
                _ => t - t0 < stop(v0),
            },
            Motion::Spring(v) => !v.settled(t),
        }
    }

    /// Whether the content is seen to pass under a finger at `t`: a pixel a frame (at 60 Hz) or more. Slower, it looks
    /// still, and a touch is meant for what it lands on (the end's spring goes on for half a second like that).
    pub fn passes(&self, t: f64) -> bool {
        self.moving(t) && self.at(t).1.abs() >= 60.0
    }

    /// Past an end, `x` is shown pulled back toward it: the further, the harder.
    fn band(&self, x: f32) -> f32 {
        let pull = |over: f32| (1.0 - 1.0 / (over * BAND / self.view + 1.0)) * self.view;
        if x < 0.0 {
            -pull(-x)
        } else if x > self.max {
            self.max + pull(x - self.max)
        } else {
            x
        }
    }

    /// A finger goes down at `t`: whatever it was doing, the content stops under it.
    pub fn hold(&mut self, t: f64) {
        let (x, _) = self.at(t);
        // Keep a rubber-banded position where it shows: invert the band so the finger picks it up there.
        let raw = if x < 0.0 || x > self.max { self.unband(x) } else { x };
        self.motion = Motion::Held { base: raw, moved: 0.0 };
    }

    fn unband(&self, shown: f32) -> f32 {
        // pull = (1 - 1/(o k / V + 1)) V  =>  o = V / k * (1 / (1 - pull / V) - 1)
        let raw = |pull: f32| self.view / BAND * (1.0 / (1.0 - (pull / self.view).min(0.999)) - 1.0);
        if shown < 0.0 { -raw(-shown) } else { self.max + raw(shown - self.max) }
    }

    /// The finger has moved the content by `moved` pixels since `hold` (positive: further into the content).
    pub fn drag(&mut self, moved: f32) {
        if let Motion::Held { base, .. } = self.motion {
            self.motion = Motion::Held { base, moved };
        }
    }

    /// The finger lifts at `t` moving the content at `velocity` pixels per second.
    pub fn release(&mut self, velocity: f32, t: f64) {
        let (x, _) = self.at(t);
        self.glide(x as f64, velocity as f64, t);
    }

    /// Goes to `x` (inside its ends) on the spring of an edge, from where it is and as fast as it moves.
    pub fn go(&mut self, x: f32, t: f64) {
        let (at, v) = self.at(t);
        let mut s = Value::new(at);
        s.retarget(x.round().clamp(0.0, self.max), EDGE, t);
        s.kick(v, t);
        self.motion = Motion::Spring(s);
    }

    /// The content length changed: an end that moved under a resting or gliding position settles it again.
    pub fn bounds(&mut self, max: f32, view: f32, t: f64) {
        let (old_max, old_view) = (self.max, self.view);
        self.max = max.max(0.0).round();
        self.view = view.max(1.0);
        if (old_max, old_view) == (self.max, self.view) || matches!(self.motion, Motion::Held { .. }) {
            return;
        }
        let (x, v) = self.at(t);
        self.glide(x as f64, v as f64, t);
    }

    fn glide(&mut self, x: f64, v: f64, t: f64) {
        let max = self.max as f64;
        let settle = |at: f64, b: f64, v: f64| {
            let mut s = Value::new(at as f32);
            s.retarget(b as f32, EDGE, t);
            s.kick(v as f32, t);
            s
        };
        // Already past an end: back with a spring, carrying the velocity.
        if x < 0.0 || x > max {
            let b = if x < 0.0 { 0.0 } else { max };
            self.motion = Motion::Spring(settle(x, b, v));
            return;
        }
        // Where the glide would stop, and if that is past an end, when it gets there and how fast.
        let end = x + v * TAU;
        let edge = if end < 0.0 || end > max {
            let b = if end < 0.0 { 0.0 } else { max };
            let s = -TAU * (1.0 - (b - x) / (v * TAU)).ln();
            let vc = v - (b - x) / TAU;
            let mut spring = Value::new(b as f32);
            spring.retarget(b as f32, EDGE, t + s);
            spring.kick(vc as f32, t + s);
            Some((t + s, spring))
        } else {
            None
        };
        // It ends on a whole pixel: the velocity that takes it there is at most a pixel a second from the finger's.
        let whole = end.round();
        self.motion = match edge {
            None if (v * TAU).abs() < STOP => Motion::Rest(x.round() as f32),
            None => Motion::Glide { x0: x, v0: (whole - x) / TAU, t0: t, edge },
            Some(_) => Motion::Glide { x0: x, v0: v, t0: t, edge },
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thrown_past_its_end_it_looks_still_long_before_it_is() {
        let mut s = Scroller { motion: Motion::Rest(0.0), max: 0.0, view: 1000.0 };
        s.hold(0.0);
        s.drag(800.0);
        s.release(6000.0, 0.0);
        let last = |f: &dyn Fn(f64) -> bool| (0..4000).map(|i| f64::from(i) / 1000.0).filter(|t| f(*t)).last().unwrap();
        let (seen, moves) = (last(&|t| s.passes(t)), last(&|t| s.moving(t)));
        println!("seen {seen} s, moving {moves} s");
        assert!(s.passes(0.05) && seen < 0.75 && moves > seen + 0.2, "{seen} {moves}");
        assert!((s.at(seen + 0.002).0).abs() < 6.0);
    }

    fn list() -> Scroller {
        Scroller { motion: Motion::Rest(0.0), max: 2000.0, view: 1000.0 }
    }

    #[test]
    fn the_finger_moves_the_content_and_past_an_end_resists() {
        let mut s = list();
        s.hold(0.0);
        s.drag(300.0);
        assert_eq!(s.at(0.1).0, 300.0);
        // 200 px past the start shows much less, and pulling further adds less and less.
        s.drag(-200.0);
        let a = s.at(0.1).0;
        s.drag(-400.0);
        let b = s.at(0.1).0;
        assert!(a < 0.0 && a > -100.0, "{a}");
        assert!(b < a && b - a > -100.0, "{a} {b}");
        // Picked up again where it shows: no jump.
        s.hold(0.2);
        assert!((s.at(0.2).0 - b).abs() < 0.01);
        s.drag(0.0);
        assert!((s.at(0.2).0 - b).abs() < 0.01);
    }

    #[test]
    fn a_glide_slows_exponentially_and_stops_where_its_velocity_says() {
        let mut s = list();
        s.release(1000.0, 1.0);
        let end = 1000.0 * TAU as f32;
        // Exact: the derivative of the position is the velocity.
        let (x1, v1) = s.at(1.3);
        let (x2, _) = s.at(1.3 + 1e-4);
        assert!(((x2 - x1) / 1e-4 - v1).abs() < 1.0, "{v1} vs {}", (x2 - x1) / 1e-4);
        assert!(s.moving(2.0));
        assert!(!s.moving(1.0 + 10.0));
        assert_eq!(s.at(11.0).0, end.round(), "at rest on a whole pixel");
        // It never steps back or jumps on its way there, and moves between pixels too.
        let mut last = s.at(1.0).0;
        for i in 1..400 {
            let x = s.at(1.0 + f64::from(i) / 60.0).0;
            assert!(x >= last && x - last < 17.0, "{last} {x}");
            last = x;
        }
        assert!((1..60).any(|i| s.at(3.0 + f64::from(i) / 60.0).0.fract() > 0.1));
        assert_eq!(s.at(11.0), s.at(20.0));
    }

    #[test]
    fn a_glide_past_an_end_hands_its_velocity_to_a_spring_that_settles_there() {
        let mut s = list();
        s.hold(0.0);
        s.drag(1900.0);
        s.release(3000.0, 0.0);
        let Motion::Glide { edge: Some((tc, _)), .. } = s.motion else { panic!("crosses the end") };
        // Continuous at the hand-over, in place and in velocity.
        let (a, va) = s.at(tc - 1e-6);
        let (b, vb) = s.at(tc + 1e-6);
        assert!((a - 2000.0).abs() < 0.1 && (b - 2000.0).abs() < 0.1, "{a} {b}");
        assert!((va - vb).abs() < 1.0, "{va} {vb}");
        // It overshoots a little, then settles at the end.
        let peak = (1..100).map(|i| s.at(tc + i as f64 * 0.01).0).fold(0.0f32, f32::max);
        assert!(peak > 2000.0 && peak < 2000.0 + 300.0, "{peak}");
        assert!(!s.moving(tc + 3.0));
        assert!((s.at(tc + 3.0).0 - 2000.0).abs() < 0.05);
    }

    #[test]
    fn released_past_an_end_it_springs_back() {
        let mut s = list();
        s.hold(0.0);
        s.drag(-300.0);
        let shown = s.at(0.0).0;
        s.release(0.0, 0.5);
        assert_eq!(s.at(0.5).0, shown);
        assert!(s.at(0.7).0 > shown);
        assert!(s.at(3.0).0.abs() < 0.05);
    }

    #[test]
    fn content_shrinking_under_the_position_settles_it_at_the_new_end() {
        let mut s = list();
        s.hold(0.0);
        s.drag(1800.0);
        s.release(0.0, 0.0);
        assert_eq!(s.at(0.1).0, 1800.0);
        s.bounds(1000.0, 1000.0, 0.2);
        assert!((s.at(5.0).0 - 1000.0).abs() < 0.05);
    }
}
