//! The light on glass from gravity (D121): the one thing Lumen's sensor service gives out (D90: no app, not even
//! the shell, sees how the phone moves).
//!
//! The light comes from the world's up. Held upright, it is the design's light (`rest`, a little left of straight
//! up); turned, it turns with the world; lying flat, up has no direction on the screen and the light eases back to
//! `rest`. Screen axes: x right, y down; the vector points at the light, length 1,
//! or shorter on its way between the two (a light nearly overhead): so it never swings round in one go.
//!
//! Wire: 8 bytes, x and y as little-endian f32, sent only when the light moved ([`follow`]).

/// How far the light may be from what the phone's tilt says (radians, about 1°): within it no frame is drawn.
pub const STEP: f32 = 0.017;

/// [`STEP`] for a phone held as gravity `g` says. The flatter it lies, the less of gravity
/// lies in the screen and the more a reading's noise turns the direction of up: the step grows by as much (a
/// phone resting on a table must send nothing; the shell glides between the lights it gets).
pub fn step(g: crate::Gravity) -> f32 {
    let [x, y, z] = g;
    let len = (x * x + y * y + z * z).sqrt();
    let upright = if len.is_finite() && len >= 1.0 { (x * x + y * y).sqrt() / len } else { 1.0 };
    STEP / upright.clamp(0.05, 1.0)
}

/// How much the light runs ahead of the phone's roll near upright: it turns `1 + LEAD` times as far for a small
/// roll (a hand tilts a phone 10-30°, and a light turned only that much barely moves along a rim).
const LEAD: f32 = 2.0;

/// From gravity (m/s², the phone's axes: x right, y top, z out of the screen) to the light on the screen.
pub fn from_gravity(g: crate::Gravity, rest: [f32; 2]) -> [f32; 2] {
    let rest = unit(rest).unwrap_or([0.0, -1.0]);
    let [x, y, z] = g;
    let len = (x * x + y * y + z * z).sqrt();
    if !len.is_finite() || len < 1.0 {
        return rest;
    }
    // Up on the screen (y down), and how much of up lies in the screen's plane.
    let up = [x / len, -y / len];
    let upright = (up[0] * up[0] + up[1] * up[1]).sqrt();
    let Some(dir) = unit(up) else { return rest };
    // The light turns from where it rests by the phone's roll, all the way round: whichever edge of the phone
    // is highest, the rims are lit from there. Held up, it runs ahead of the roll (`LEAD` times the roll's sine:
    // three times the roll for a small one, the roll itself again upside down, so there is no seam where the
    // roll wraps and every direction is reached within a hand's tilt). Lying nearly flat it is the roll alone:
    // there a small tilt already swings up right round.
    let roll = dir[0].atan2(-dir[1]);
    let a = roll + LEAD * dir[0] * smoothstep(0.15, 0.5, upright);
    let (sin, cos) = a.sin_cos();
    let turned = [rest[0] * cos - rest[1] * sin, rest[0] * sin + rest[1] * cos];
    // Flat on a table the direction of up is noise: the light eases back to where it rests. Straight across, not
    // round: when it stood opposite, it passes overhead (made length 1 there, it flipped over within a degree).
    let w = smoothstep(0.04, 0.2, upright);
    [rest[0] + (turned[0] - rest[0]) * w, rest[1] + (turned[1] - rest[1]) * w]
}

/// The light to send after `sent`, now that the tilt says `now`: `None` while it is within `slack` of it, else as
/// far as `slack` behind it. A slow tilt so moves the light a little with every reading; sent only when it had
/// moved by a whole step, it went in steps, and showed them. A phone at rest still sends nothing.
pub fn follow(sent: [f32; 2], now: [f32; 2], slack: f32) -> Option<[f32; 2]> {
    let d = [now[0] - sent[0], now[1] - sent[1]];
    let far = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let go = (far.is_finite() && far > slack).then_some((far - slack) / far)?;
    Some([sent[0] + d[0] * go, sent[1] + d[1] * go])
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn unit(v: [f32; 2]) -> Option<[f32; 2]> {
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt();
    (l.is_finite() && l > 1e-4).then(|| [v[0] / l, v[1] / l])
}

/// The angle between two lights (radians).
#[cfg(test)]
fn turn(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos()
}

pub fn encode(l: [f32; 2]) -> [u8; 8] {
    let mut b = [0; 8];
    b[..4].copy_from_slice(&l[0].to_le_bytes());
    b[4..].copy_from_slice(&l[1].to_le_bytes());
    b
}

/// A light from the wire (foreign bytes): only finite, and no longer than 1.
pub fn decode(b: [u8; 8]) -> Option<[f32; 2]> {
    let [a0, a1, a2, a3, b0, b1, b2, b3] = b;
    let l = [f32::from_le_bytes([a0, a1, a2, a3]), f32::from_le_bytes([b0, b1, b2, b3])];
    let len = (l[0] * l[0] + l[1] * l[1]).sqrt();
    // (Two huge numbers have no finite length.)
    len.is_finite().then(|| if len > 1.0 { [l[0] / len, l[1] / len] } else { l })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: [f32; 2] = [-0.45, -0.893];

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
    }

    #[test]
    fn the_light_follows_the_worlds_up() {
        let r = unit(REST).unwrap();
        // Upright: the design's light.
        assert!(near(from_gravity([0.0, 9.8, 0.0], REST), r));
        // Flat on a table: up is out of the screen; the design's light.
        assert!(near(from_gravity([0.3, 0.1, 9.8], REST), r));
        // Rolled 10° (its top to the left: up leans to the phone's +x): the light turns about three times that,
        // clockwise on the screen, so a hand's small tilt shows along the rims.
        let a = 10f32.to_radians();
        let l = from_gravity([9.8 * a.sin(), 9.8 * a.cos(), 0.0], REST);
        assert!((turn(l, r) - 3.0 * a).abs() < 0.02 && l[0] > r[0], "{l:?}");
        // Upside down: the light has gone half-way round, to the other side of the rims.
        assert!(near(from_gravity([0.0, -9.8, 0.0], REST), [-r[0], -r[1]]));
        // All the way round: turning the phone once lights every direction (each 10° of the circle is met), and
        // smoothly, no step between nearby readings.
        let mut last = from_gravity([0.0, 9.8, 0.0], REST);
        let mut met = [false; 36];
        for i in 1..=3600 {
            let a = (i as f32 / 10.0).to_radians();
            let l = from_gravity([9.8 * a.sin(), 9.8 * a.cos(), 0.0], REST);
            assert!(turn(l, last) < 0.02, "at {i}: {last:?} -> {l:?}");
            met[((l[1].atan2(l[0]).to_degrees() + 360.0) % 360.0 / 10.0) as usize % 36] = true;
            last = l;
        }
        assert!(met.iter().all(|m| *m), "{met:?}");
        // Within a hand's tilt (60° either way) the light already reaches right round.
        let mut met = [false; 36];
        for i in -600..=600 {
            let a = (i as f32 / 10.0).to_radians();
            let l = from_gravity([9.8 * a.sin(), 9.8 * a.cos(), 0.0], REST);
            met[((l[1].atan2(l[0]).to_degrees() + 360.0) % 360.0 / 10.0) as usize % 36] = true;
        }
        assert!(met.iter().filter(|m| **m).count() >= 30, "{met:?}");
        // Lying low (12° from the table), tipped toward each side in turn: lit from that side.
        for (g, to) in
            [([1.96, 0.0, 9.6], [1.0, 0.0]), ([-1.96, 0.0, 9.6], [-1.0, 0.0]), ([0.0, -1.96, 9.6], [0.0, 1.0])]
        {
            let l = from_gravity(g, [0.0, -1.0]);
            assert!(l[0] * to[0] + l[1] * to[1] > 0.95, "{g:?}: {l:?}");
        }
        // Laid flat from any side, the opposite of where the light rests too: it never jumps.
        for side in 0..36 {
            let (s, c) = (side as f32 * 10.0).to_radians().sin_cos();
            let at = |deg: f32| {
                let (up, out) = deg.to_radians().sin_cos();
                from_gravity([9.8 * up * s, 9.8 * up * c, 9.8 * out], REST)
            };
            let mut last = at(90.0);
            for i in (0..900).rev() {
                let l = at(i as f32 / 10.0);
                let gone = (l[0] - last[0]).hypot(l[1] - last[1]);
                assert!(gone < 0.05, "from side {side}, {} degrees up: {last:?} -> {l:?}", i as f32 / 10.0);
                last = l;
            }
            assert!(near(last, r), "flat, it rests: {last:?}");
        }
        // The step worth sending: a degree held up, more the flatter the phone lies (its noise turns up further).
        assert_eq!(step([0.0, 9.8, 0.0]), STEP);
        assert!((step([1.2, 0.0, 9.7]) - STEP / 0.1228).abs() < 0.01);
        assert_eq!(step([0.0, 0.0, 9.8]), STEP / 0.05);
        assert_eq!(step([f32::NAN, 0.0, 0.0]), STEP);
        // No reading worth the name: the design's light.
        assert!(near(from_gravity([0.0, 0.0, 0.0], REST), r));
        assert!(near(from_gravity([f32::NAN, 9.8, 0.0], REST), r));
        // Held up, length 1; never more.
        for g in [[1.0, 2.0, 9.0], [5.0, 5.0, 5.0], [-3.0, 0.5, 9.0]] {
            let l = from_gravity(g, REST);
            assert!(((l[0] * l[0] + l[1] * l[1]).sqrt() - 1.0).abs() < 1e-4, "{g:?}");
        }
        assert!(from_gravity([0.3, -1.0, 9.8], REST).iter().map(|v| v * v).sum::<f32>() <= 1.0001);
    }

    #[test]
    fn a_slow_tilt_moves_the_light_every_reading_and_a_phone_at_rest_not_at_all() {
        let at = |a: f32| [a.sin(), -a.cos()];
        // A tenth of the slack a reading: after the first ones each reading moves it, by as much, not a step.
        let (mut sent, mut quiet) = (at(0.0), 0);
        for i in 1..=200 {
            match follow(sent, at(i as f32 * STEP * 0.1), STEP) {
                Some(l) => {
                    assert!((l[0] - sent[0]).hypot(l[1] - sent[1]) < STEP * 0.15, "reading {i}");
                    sent = l;
                }
                None => quiet += 1,
            }
        }
        assert!(quiet <= 11, "{quiet}");
        let left = at(200.0 * STEP * 0.1);
        assert!((left[0] - sent[0]).hypot(left[1] - sent[1]) < STEP * 1.05);
        // Noise within the slack: nothing.
        let held = sent;
        for i in 0..100 {
            let noise = STEP * 0.4 * if i % 2 == 0 { 1.0 } else { -1.0 };
            let now = 20.0 * STEP - STEP * 0.5 + noise;
            assert_eq!(follow(held, at(now), STEP), None);
        }
        assert_eq!(follow(sent, [f32::NAN, 0.0], STEP), None);
    }

    #[test]
    fn the_wire_takes_only_directions() {
        let l = [0.6, -0.8];
        assert!(near(decode(encode(l)).unwrap(), l));
        assert!(near(decode(encode([3.0, -4.0])).unwrap(), l), "no longer than 1");
        assert_eq!(decode(encode([0.0, 0.25])), Some([0.0, 0.25]), "nearly overhead");
        assert_eq!(decode(encode([f32::MAX, f32::MAX])), None);
        assert_eq!(decode(encode([f32::NAN, 1.0])), None);
        assert_eq!(decode(encode([f32::INFINITY, 0.0])), None);
        assert!((turn([0.0, -1.0], [1.0, 0.0]) - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }
}
