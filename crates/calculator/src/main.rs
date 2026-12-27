//! Calculator: an installed app (A3) on the app kit (D125). The display at the top, twenty keys below; the waiting
//! operation's key stays lit until the next number starts.

mod calc;

use calc::{Calc, Key, Op};
use lumenapp::kit::*;
use lumenapp::{Align, WHITE};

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

const ORANGE: u32 = 0xff9f_0aff;
const ORANGE_LIT: u32 = 0xffd6_9eff;
const DIGIT: u32 = 0xffff_ff24;
const EDIT: u32 = 0xffff_ff4a;
const GAP: f32 = 12.0;
/// A key's height (units): well above the 48-unit touch minimum.
const KEY: f32 = 70.0;

fn key_colour(k: Key, look: Look, lit: Option<Op>) -> (u32, u32) {
    match look {
        Look::Op if matches!(k, Key::Op(o) if Some(o) == lit) => (ORANGE_LIT, ORANGE),
        Look::Op => (ORANGE, WHITE),
        Look::Edit => (EDIT, WHITE),
        Look::Digit => (DIGIT, WHITE),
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

    fn view(&self, (w, _): (f32, f32)) -> View<Key> {
        // Key widths from the room: four columns and three gaps across.
        let one = ((w - 36.0 - 3.0 * GAP) / 4.0).max(48.0);
        let key = |&(name, k, span, look): &(&str, Key, f32, Look)| {
            let (bg, fg) = key_colour(k, look, self.waiting());
            let name = if k == Key::Clear && !self.all_clear() { "C" } else { name };
            let words = text(name).text_size(if look == Look::Op { 34.0 } else { 30.0 }).color(fg);
            // A wide key covers its columns and the gaps between them.
            column(vec![if look == Look::Digit { words } else { words.bold() }])
                .cross(Cross::Center)
                .main(Main::Center)
                .size(one * span + GAP * (span - 1.0), KEY)
                .fill(bg, KEY / 2.0)
                .on_tap(k)
        };
        // The display: the number, right-aligned, at the bottom of the room the keys leave.
        let shown = text(self.display()).text_size(display_size(self.display())).color(WHITE).align(Align::End);
        let mut parts = vec![column(vec![shown]).main(Main::End).padding_each(8.0, 0.0, 8.0, 10.0).grow(1.0)];
        parts.extend(ROWS.iter().map(|r| row(r.iter().map(key).collect()).main(Main::Center).spacing(GAP)));
        column(parts).spacing(GAP).padding_each(18.0, 8.0, 18.0, 24.0).grow(1.0)
    }

    fn update(&mut self, k: Key, _: &mut Sys) -> std::io::Result<()> {
        self.press(k);
        Ok(())
    }
}

fn main() {
    lumenapp::kit::main("calculator", Calc::new());
}
