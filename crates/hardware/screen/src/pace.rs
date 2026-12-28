//! When to start a frame (task X1): as late as what it costs allows, so it shows the finger where it is, not
//! where it was. A frame started on a vsync and finished in a few milliseconds waits out the rest of the period
//! before it is sent, and what it shows is a period older than it had to be. The pacer starts it later: late
//! enough that the processor's part ends just before the vsync it is sent on, and that the GPU's part ends
//! before the vsync it is shown on. Both parts are measured (the largest of the last frames), never assumed; a
//! frame that came late moves every start earlier at once, and on-time frames move it back slowly.

/// The largest of the last values.
#[derive(Debug, Default, Clone, Copy)]
struct Recent {
    v: [u64; Recent::N],
    at: usize,
}

impl Recent {
    const N: usize = 12;

    fn add(&mut self, x: u64) {
        if let Some(slot) = self.v.get_mut(self.at % Recent::N) {
            *slot = x;
        }
        self.at = self.at.wrapping_add(1);
    }

    fn max(&self) -> u64 {
        self.v.iter().copied().max().unwrap_or(0)
    }
}

/// The processor's part is to end this long before the vsync its frame is sent on.
const SEND_MARGIN_NS: u64 = 2_000_000;
/// The GPU's part is to end this long before the vsync its frame is shown on (the display takes the frame a
/// little before the vsync, and a GPU's time varies).
const SHOW_MARGIN_NS: u64 = 4_000_000;
/// A late frame starts every frame this much earlier…
const LATE_STEP_NS: u64 = 2_000_000;
/// …and each frame on time gives this much of it back (a late frame is paid back over ~7 s of frames).
const BACK_STEP_NS: u64 = 5_000;

#[derive(Debug, Default)]
pub struct Pacer {
    cpu: Recent,
    gpu: Recent,
    gpu_known: bool,
    /// Extra room after late frames.
    room: u64,
    /// Frames still to be measured before any is held ([`Pacer::gesture`]).
    blind: u32,
}

/// Frames at a gesture's start that are measured and not held: the GPU time of a frame is known a frame or two
/// after it, so after these the largest seen is of this gesture's own frames.
const GESTURE_FRAMES: u32 = 4;

impl Pacer {
    /// A frame was drawn: its processor time from its start to the end of the renderer's calls, and the GPU time
    /// of the newest frame seen done (where the kernel tells).
    pub fn frame(&mut self, cpu_ns: u64, gpu_ns: Option<u64>) {
        self.blind = self.blind.saturating_sub(1);
        self.cpu.add(cpu_ns);
        if let Some(g) = gpu_ns {
            self.gpu.add(g);
            self.gpu_known = true;
        }
    }

    /// A frame reached the glass: `late` when it missed the vsync it was sent for.
    pub fn shown(&mut self, late: bool, period_ns: u64) {
        self.room = if late {
            self.room.saturating_add(LATE_STEP_NS).min(period_ns)
        } else {
            self.room.saturating_sub(BACK_STEP_NS)
        };
    }

    /// What the starts are worked out from, for the frame log: the processor's and the GPU's largest recent
    /// times and the room kept after late frames (ms).
    pub fn describe(&self) -> String {
        let ms = |ns: u64| ns.min(1_000_000_000) as f64 / 1e6;
        let gpu = if self.gpu_known { format!("{:.1}", ms(self.gpu.max())) } else { "?".into() };
        format!("cpu {:.1}, gpu {gpu}, room {:.1}", ms(self.cpu.max()), ms(self.room))
    }

    /// Nothing is known about the frames to come (the start, the screen turned on): the next frames start at
    /// once until there are measurements again. Not needed after a mere pause: the first frame after one is
    /// never held (nothing was drawn before it), and if it is a heavy one it counts for those after it.
    pub fn reset(&mut self) {
        (self.cpu, self.gpu, self.gpu_known) = (Recent::default(), Recent::default(), false);
        // As if a frame of a whole period had been seen: no wait until `Recent::N` real ones replaced it.
        self.cpu.add(u64::MAX / 4);
    }

    /// A finger starts to move something: the frames to come are of another kind than those before (a glass
    /// panel pulled down costs the GPU 11 ms where the home at rest cost 5), so what was measured says nothing
    /// about them. The first frames of the gesture start at once and are measured; then frames are held again.
    pub fn gesture(&mut self) {
        (self.cpu, self.gpu, self.gpu_known) = (Recent::default(), Recent::default(), false);
        self.blind = GESTURE_FRAMES;
    }

    /// Whether a frame started now is seen a period after the next vsync, `to_vsync_ns` away, and not from that one:
    /// `flying`, the frame before it is still on its way there; or it takes longer than what is left.
    pub fn after_next(&self, flying: bool, to_vsync_ns: u64, period_ns: u64) -> bool {
        let gpu = if self.gpu_known { self.gpu.max() } else { period_ns / 4 * 3 };
        flying || self.cpu.max().min(period_ns).saturating_add(gpu).saturating_add(SEND_MARGIN_NS) > to_vsync_ns
    }

    /// How long to wait before starting the next frame, `to_vsync_ns` before the vsync it will be sent on (the
    /// frame before it is on the glass then). 0: start now.
    pub fn wait_ns(&self, to_vsync_ns: u64, period_ns: u64) -> u64 {
        if period_ns == 0 || self.blind > 0 {
            return 0;
        }
        // A quarter more than the largest seen: the next frame may be the largest yet.
        let cpu = self.cpu.max().saturating_add(self.cpu.max() / 4);
        // A GPU nobody measures is taken to need most of a period.
        let gpu = if self.gpu_known { self.gpu.max() } else { period_ns / 4 * 3 };
        // Sent on the vsync, with the processor's part done before it…
        let for_send = to_vsync_ns.saturating_sub(cpu.saturating_add(SEND_MARGIN_NS).saturating_add(self.room));
        // …and shown on the one after, with the GPU's part done before that.
        let both = cpu.saturating_add(gpu).saturating_add(SHOW_MARGIN_NS).saturating_add(self.room);
        let for_show = to_vsync_ns.saturating_add(period_ns).saturating_sub(both);
        for_send.min(for_show)
    }
}

/// The time a frame's picture is of. A frame starts at any moment of its period (held back or not, after a long wait or
/// a short one); motion worked out for that moment moves in uneven steps though every frame is shown on time. The
/// picture is of the vsync the frame will be seen from instead: a period after the one before it, whenever it was
/// started. That vsync is the next one when nothing is on its way to the glass and there is time, else the one after:
/// after a pass that drew nothing (a finger that held still for a moment) a frame is seen a period sooner after its
/// start than in a stream, and motion that does not know it takes a double step there.
#[derive(Debug, Default)]
pub struct Clock {
    last: Picture,
}

/// What time a frame's picture is of, and where the fingers are taken in it: about the frame's start (nothing newer is
/// known), in steps as even as the picture's own.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Picture {
    pub at: u64,
    pub touch: u64,
}

/// How much a picture's lead on its frame's start may change from one frame to the next ([`Picture::touch`]).
const LEAD_STEP_NS: u64 = 1_000_000;

impl Clock {
    /// The picture of the frame starting at `now`, `to_vsync` before the display's next vsync (None: the display does
    /// not tell, the frame's own start then). `after`: it is seen a period after that one ([`Pacer::after_next`]). Never before the last one drawn. Asking changes nothing: a loop also
    /// wakes for what draws no frame, and a picture nobody saw is no step ([`Clock::drawn`]).
    pub fn frame(&self, now: u64, to_vsync: Option<u64>, period: u64, after: bool) -> Picture {
        let last = self.last.at;
        let Some(to) = to_vsync.filter(|_| period > 0) else {
            let at = last.max(now);
            return Picture { at, touch: at };
        };
        let next = now.saturating_add(to).saturating_add(if after { period } else { 0 });
        let (due, half) = (last.saturating_add(period), period / 2);
        if next > due.saturating_add(half) {
            // The first after a pause, or a vsync was missed.
            return Picture { at: next, touch: now };
        }
        // The vsync nearest to a period on (no two pictures are of one vsync). An eighth of
        // the difference is taken at a time: the display's own times vary a little, the period is a round number.
        let near = if next.saturating_add(half) < due { next.saturating_add(period) } else { next };
        let at = if near >= due { due + (near - due) / 8 } else { due - (due - near).min(half) / 8 };
        let was = last.saturating_sub(self.last.touch);
        let lead = at.saturating_sub(now).clamp(was.saturating_sub(LEAD_STEP_NS), was.saturating_add(LEAD_STEP_NS));
        Picture { at, touch: at.saturating_sub(lead) }
    }

    /// The frame with this picture was sent.
    pub fn drawn(&mut self, p: Picture) {
        self.last = p;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_period_after_the_one_before_it_whenever_it_starts() {
        let mut c = Clock::default();
        // Vsyncs every 16.5 ms where the display says 16.67; starts anywhere from 0.2 to 14 ms after one.
        let real = 16_500_000u64;
        let (mut last, mut touch) = (0, 0);
        for i in 0..200u64 {
            let into = [200_000, 9 * MS, 12 * MS, 14 * MS][(i % 4) as usize];
            // (The loop looks twice in some periods: only what is drawn is a step.)
            if i % 3 == 0 {
                c.frame(1000 * MS + i * real + into / 2, Some(real - into / 2), P, true);
            }
            let p = c.frame(1000 * MS + i * real + into, Some(real - into), P, true);
            c.drawn(p);
            let at = p.at;
            if i > 40 {
                assert!((at - last).abs_diff(real) < 60_000, "frame {i}: {}", at - last);
                assert!((p.touch - touch).abs_diff(real) <= LEAD_STEP_NS + 60_000);
            }
            (last, touch) = (at, p.touch);
        }
        // A missed vsync: the picture is two periods on.
        let at = c.frame(last + MS, Some(real - MS), P, true).at;
        assert!((at - last).abs_diff(2 * real) < 2 * MS);
    }

    #[test]
    fn two_starts_in_one_period_are_two_pictures() {
        let mut c = Clock::default();
        let mut draw = |now, to, period, after| {
            let p = c.frame(now, to, period, after);
            c.drawn(p);
            p.at
        };
        assert_eq!(draw(1003 * MS, Some(P - 3 * MS), P, false), 1000 * MS + P);
        assert_eq!(draw(1006 * MS, Some(P - 6 * MS), P, true), 1000 * MS + 2 * P);
        // And so it stays, a period on each time.
        assert_eq!(draw(1000 * MS + P, Some(P), P, true), 1000 * MS + 3 * P);
        assert_eq!(draw(1000 * MS + 3 * P - 7 * MS, Some(7 * MS), P, true), 1000 * MS + 4 * P, "held back");
        // The pass after it drew nothing and waited for the vsync: nothing is on its way, the next frame is seen from the
        // vsync after that, a period on (and not two).
        assert_eq!(draw(1000 * MS + 4 * P, Some(P), P, false), 1000 * MS + 5 * P);
        assert_eq!(draw(5000 * MS, Some(MS), P, false), 5001 * MS, "after a pause: the next vsync");
        // A display that does not tell: the start, never back.
        assert_eq!(draw(5000 * MS, None, 0, false), 5001 * MS);
        assert_eq!(c.frame(6000 * MS, None, 0, false), Picture { at: 6000 * MS, touch: 6000 * MS });
    }

    const MS: u64 = 1_000_000;
    const P: u64 = 16_666_667;

    #[test]
    fn a_light_frame_starts_just_before_its_vsync() {
        let mut p = Pacer::default();
        for _ in 0..20 {
            p.frame(2 * MS, Some(5 * MS));
        }
        // 2 ms of processor (taken as 2.5) and 2 ms spare before the vsync: started 4.5 ms before it.
        assert_eq!(p.wait_ns(16 * MS, P), 16 * MS - 4 * MS - MS / 2);
        // Already closer to the vsync than that: at once.
        assert_eq!(p.wait_ns(3 * MS, P), 0);
    }

    #[test]
    fn a_heavy_gpu_frame_starts_earlier_and_a_full_one_at_once() {
        let mut p = Pacer::default();
        for _ in 0..20 {
            p.frame(4 * MS, Some(15 * MS));
        }
        // The GPU needs 15 ms before the vsync after the next (4 ms spare), the processor 5 before that:
        // 16 + 16.7 - (5 + 15 + 4) = 8.7 ms from now (for the send alone it could be 9).
        assert_eq!(p.wait_ns(16 * MS, P), 16 * MS + P - 24 * MS);
        for _ in 0..20 {
            p.frame(8 * MS, Some(20 * MS));
        }
        assert_eq!(p.wait_ns(16 * MS, P), 0, "more than fits: no wait at all");
    }

    #[test]
    fn one_heavy_frame_counts_for_the_frames_after_it() {
        let mut p = Pacer::default();
        for _ in 0..20 {
            p.frame(MS, Some(2 * MS));
        }
        let light = p.wait_ns(16 * MS, P);
        p.frame(10 * MS, Some(2 * MS));
        assert!(p.wait_ns(16 * MS, P) < light - 8 * MS, "the page that painted may paint again");
        for _ in 0..Recent::N {
            p.frame(MS, Some(2 * MS));
        }
        assert_eq!(p.wait_ns(16 * MS, P), light);
    }

    #[test]
    fn a_frame_is_seen_from_the_next_vsync_when_nothing_is_before_it_and_there_is_time() {
        let mut p = Pacer::default();
        for _ in 0..20 {
            p.frame(4 * MS, Some(9 * MS));
        }
        assert!(!p.after_next(false, 16 * MS, P));
        assert!(p.after_next(true, 16 * MS, P), "one is on its way");
        assert!(p.after_next(false, 14 * MS, P), "4 + 9 ms and room do not fit");
    }

    #[test]
    fn a_late_frame_makes_room_and_frames_on_time_take_it_back_slowly() {
        let mut p = Pacer::default();
        for _ in 0..20 {
            p.frame(2 * MS, Some(5 * MS));
        }
        let before = p.wait_ns(16 * MS, P);
        p.shown(true, P);
        assert_eq!(p.wait_ns(16 * MS, P), before - 2 * MS);
        for _ in 0..200 {
            p.shown(false, P);
        }
        assert_eq!(p.wait_ns(16 * MS, P), before - MS);
        // Late for ever: the room stops at a period (no wait is left long before).
        for _ in 0..100 {
            p.shown(true, P);
        }
        assert_eq!(p.wait_ns(16 * MS, P), 0);
    }

    #[test]
    fn a_gesture_starts_unheld_and_is_held_by_its_own_frames() {
        let mut p = Pacer::default();
        for _ in 0..20 {
            p.frame(MS, Some(3 * MS));
        }
        let light = p.wait_ns(16 * MS, P);
        assert!(light > 10 * MS);
        p.gesture();
        for _ in 0..GESTURE_FRAMES {
            assert_eq!(p.wait_ns(16 * MS, P), 0, "not held while its first frames are measured");
            p.frame(3 * MS, Some(12 * MS));
        }
        // By this gesture's frames, not the light ones before it: 3.75 ms of processor and 2 spare before the
        // vsync (the GPU's 12 ms fit the period after it).
        assert_eq!(p.wait_ns(16 * MS, P), 16 * MS - 5 * MS - 3 * MS / 4);
    }

    #[test]
    fn nothing_measured_means_no_wait() {
        let mut p = Pacer::default();
        p.reset();
        assert_eq!(p.wait_ns(16 * MS, P), 0);
        for _ in 0..Recent::N - 2 {
            p.frame(MS, None);
        }
        assert_eq!(p.wait_ns(16 * MS, P), 0, "still within the frames after a pause");
        p.frame(MS, None);
        p.frame(MS, None);
        // An unmeasured GPU is given three quarters of a period.
        assert!(p.wait_ns(16 * MS, P) > 0);
        assert_eq!(p.wait_ns(0, 0), 0);
    }
}
