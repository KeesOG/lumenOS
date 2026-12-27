//! Calculator: an installed app (A3) on the app kit (D125). The display at the top, twenty keys below; the waiting
//! operation's key stays lit until the next number starts.

mod calc;

use calc::{Calc, Key, Op};
use lumenapp::kit::*;
use lumenapp::{Align, Radius, Role};

/// How a key looks: a digit, an editing key, an operation.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Digit,
    Edit,
    Op,
}

/// The keys, row by row: the label, what it does, its width in columns, its look.
const ROWS: [&[(&str, Key, f32, Look)]; 5] = [
    &[
        ("AC", Key::Clear, 1.0, Look::Edit),
        ("±", Key::Sign, 1.0, Look::Edit),
        ("%", Key::Percent, 1.0, Look::Edit),
        ("÷", Key::Op(Op::Div), 1.0, Look::Op),
    ],
    &[
        ("7", Key::Digit(7), 1.0, Look::Digit),
        ("8", Key::Digit(8), 1.0, Look::Digit),
        ("9", Key::Digit(9), 1.0, Look::Digit),
        ("×", Key::Op(Op::Mul), 1.0, Look::Op),
    ],
    &[
        ("4", Key::Digit(4), 1.0, Look::Digit),
        ("5", Key::Digit(5), 1.0, Look::Digit),
        ("6", Key::Digit(6), 1.0, Look::Digit),
        ("−", Key::Op(Op::Sub), 1.0, Look::Op),
    ],
    &[
        ("1", Key::Digit(1), 1.0, Look::Digit),
        ("2", Key::Digit(2), 1.0, Look::Digit),
        ("3", Key::Digit(3), 1.0, Look::Digit),
        ("+", Key::Op(Op::Add), 1.0, Look::Op),
    ],
    &[("0", Key::Digit(0), 2.0, Look::Digit), (".", Key::Point, 1.0, Look::Digit), ("=", Key::Equals, 1.0, Look::Op)],
];

const GAP: f32 = 10.0;
/// Around the keys, inside their pane.
const EDGE: f32 = 14.0;
/// A key's height (units) where there is room for it: well above the 48-unit touch minimum.
const KEY: f32 = 70.0;
/// The room the number needs over the keys, at its largest.
const DISPLAY: f32 = 104.0;

/// A key's height in a room `h` high: on a short screen lower ones, so that the number stays clear of them.
fn key_height(h: f32) -> f32 {
    // Over and under the page, the page's gap, the pane's edges, the gaps between five rows.
    let around = 8.0 + 10.0 + GAP + 2.0 * EDGE + 4.0 * GAP;
    ((h - around - DISPLAY) / ROWS.len() as f32).clamp(48.0, KEY)
}

/// A key's card and its ink, in the user's style.
fn key_colour(look: Look) -> (Role, Role) {
    match look {
        Look::Op => (Role::Accent, Role::OnAccent),
        Look::Edit | Look::Digit => (Role::Veil, Role::OnSurface),
    }
}

/// The display's text size: smaller as the number grows, so it always fits.
fn display_size(s: &str) -> f32 {
    match s.chars().count() {
        0..=6 => 76.0,
        7..=8 => 62.0,
        9..=10 => 52.0,
        _ => 42.0,
    }
}

impl App for Calc {
    type Msg = Key;

    fn view(&self, (w, h): (f32, f32)) -> View<Key> {
        // Key widths from the room: four columns and three gaps across, in the pane.
        let one = ((w - 2.0 * EDGE - 3.0 * GAP) / 4.0).max(48.0);
        let high = key_height(h);
        let key = |&(name, k, span, look): &(&str, Key, f32, Look)| {
            let (bg, fg) = key_colour(look);
            let name = if k == Key::Clear && !self.all_clear() { "C" } else { name };
            let words = text(name).text_size(if look == Look::Op { 34.0 } else { 30.0 }).color(fg);
            // A wide key covers its columns and the gaps between them.
            column(vec![if look == Look::Digit { words } else { words.bold() }])
                .cross(Cross::Center)
                .main(Main::Center)
                .size(one * span + GAP * (span - 1.0), high)
                .fill(bg, Radius::Full)
                // The operation that waits for its second number stays lit.
                .selected(matches!(k, Key::Op(o) if Some(o) == self.waiting()))
                .on_tap(k)
        };
        // The display: the number, right-aligned, at the bottom of the room the keys leave.
        let shown = text(self.display()).text_size(display_size(self.display())).align(Align::End);
        let display = column(vec![shown]).main(Main::End).padding_each(EDGE, 0.0, EDGE, 10.0).grow(1.0);
        // The keys on one pane of glass.
        let keys = ROWS.iter().map(|r| row(r.iter().map(key).collect()).main(Main::Center).spacing(GAP)).collect();
        let pad = column(keys).spacing(GAP).padding_each(0.0, EDGE, 0.0, EDGE).fill(Role::Surface, Radius::Xl);
        column(vec![display, pad]).spacing(GAP).padding_each(0.0, 8.0, 0.0, 10.0).grow(1.0)
    }

    fn update(&mut self, k: Key, _: &mut Sys) -> std::io::Result<()> {
        self.press(k);
        Ok(())
    }
}

pub fn main() {
    lumenapp::kit::main("calculator", Calc::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_leave_room_for_the_number() {
        assert_eq!(key_height(700.0), KEY);
        for h in [450.0, 480.0, 520.0] {
            let keys = 5.0 * key_height(h) + 4.0 * GAP + 2.0 * EDGE + GAP + 18.0;
            assert!(key_height(h) >= 48.0 && h - keys >= DISPLAY - 0.1, "{h}");
        }
        assert_eq!(key_height(100.0), 48.0, "never under a finger's size");
    }
}
