//! Phone: an installed app (A3) on the app kit (D125). A dial pad: the number grows as it is typed, the green key
//! calls. Calls need the telephony service (M4, next); until it runs the app says so instead of pretending.

use lumenapp::kit::*;
use lumenapp::{Align, Elevation, WHITE};

/// The pad: each key's digit and the letters under it.
const PAD: [[(&str, &str); 3]; 4] = [
    [("1", ""), ("2", "ABC"), ("3", "DEF")],
    [("4", "GHI"), ("5", "JKL"), ("6", "MNO")],
    [("7", "PQRS"), ("8", "TUV"), ("9", "WXYZ")],
    [("*", ""), ("0", "+"), ("#", "")],
];
/// A key's side (units): round keys, well above the 48-unit touch minimum.
const KEY: f32 = 76.0;
const GAP: f32 = 26.0;
/// The longest number typed.
const MAX: usize = 24;
const GREEN: u32 = 0x34c7_59ff;
const KEY_FILL: u32 = 0xffff_ff24;
const DIM: u32 = 0xffff_ffa0;

#[derive(Default)]
struct Phone {
    typed: String,
    /// What the app has to say about the call.
    said: &'static str,
}

#[derive(Clone, Copy)]
enum Msg {
    Digit(&'static str),
    Call,
    Delete,
}

/// A round key-sized cell.
fn cell(inside: Vec<View<Msg>>) -> View<Msg> {
    column(inside).cross(Cross::Center).main(Main::Center).size(KEY, KEY)
}

/// A row of three key-wide cells, centred.
fn pad_row(cells: Vec<View<Msg>>) -> View<Msg> {
    row(cells).cross(Cross::Center).main(Main::Center).spacing(GAP)
}

impl App for Phone {
    type Msg = Msg;

    fn view(&self, _room: (f32, f32)) -> View<Msg> {
        // The number and a note under it, at the bottom of the room the pad leaves.
        let size = if self.typed.len() > 13 { 30.0 } else { 40.0 };
        let number = text(self.typed.as_str()).text_size(size).color(WHITE).align(Align::Center);
        let note = text(self.said).text_size(14.0).color(DIM).align(Align::Center);
        let mut parts =
            vec![column(vec![number, note]).main(Main::End).spacing(8.0).padding_each(0.0, 0.0, 0.0, 14.0).grow(1.0)];
        parts.extend(PAD.iter().map(|line| {
            let key = |&(digit, letters): &(&'static str, &str)| {
                let mut inside = vec![text(digit).text_size(if digit == "*" { 38.0 } else { 32.0 }).color(WHITE)];
                if !letters.is_empty() {
                    inside.push(text(letters).text_size(10.0).color(DIM).bold());
                }
                cell(inside).fill(KEY_FILL, KEY / 2.0).on_tap(Msg::Digit(digit))
            };
            pad_row(line.iter().map(key).collect())
        }));
        // The call key in the middle; delete to its right once there is something to delete.
        let call = cell(vec![text("Call").text_size(19.0).color(WHITE).bold()]);
        let delete = match self.typed.is_empty() {
            true => cell(vec![]),
            false => cell(vec![text("Delete").text_size(15.0).color(WHITE).bold()]).on_tap(Msg::Delete),
        };
        let call = call.fill(GREEN, KEY / 2.0).lift(Elevation::Low).on_tap(Msg::Call);
        parts.push(pad_row(vec![cell(vec![]), call, delete]));
        column(parts).spacing(18.0).padding_each(20.0, 0.0, 20.0, 30.0).grow(1.0)
    }

    fn update(&mut self, m: Msg, _: &mut Sys) -> std::io::Result<()> {
        self.said = "";
        match m {
            Msg::Call if self.typed.is_empty() => self.said = "Type a number first",
            Msg::Call => self.said = "No mobile network service yet: calls come next",
            Msg::Delete => drop(self.typed.pop()),
            Msg::Digit(d) if self.typed.len() < MAX => self.typed.push_str(d),
            Msg::Digit(_) => {}
        }
        Ok(())
    }
}

fn main() {
    lumenapp::kit::main("phone", Phone::default());
}
