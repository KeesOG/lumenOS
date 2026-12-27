//! Phone: an installed app (A3) on the app kit (D125). A dial pad: the number grows as it is typed, the green key
//! calls. Calls need the telephony service (M4, next); until it runs the app says so instead of pretending.

use lumenapp::kit::*;
use lumenapp::{Align, Radius, Role};

/// The pad: each key's digit and the letters under it.
const PAD: [[(&str, &str); 3]; 4] = [
    [("1", ""), ("2", "ABC"), ("3", "DEF")],
    [("4", "GHI"), ("5", "JKL"), ("6", "MNO")],
    [("7", "PQRS"), ("8", "TUV"), ("9", "WXYZ")],
    [("*", ""), ("0", "+"), ("#", "")],
];
/// A key's side (units): round keys, well above the 48-unit touch minimum.
const KEY: f32 = 72.0;
const GAP: f32 = 26.0;
/// The longest number typed.
const MAX: usize = 24;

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
        let number = text(self.typed.as_str()).text_size(size).align(Align::Center);
        let note = text(self.said).text_size(14.0).color(Role::OnSurfaceDim).align(Align::Center);
        let shown = column(vec![number, note]).main(Main::End).spacing(8.0).padding_each(0.0, 0.0, 0.0, 6.0).grow(1.0);
        let mut keys: Vec<_> = PAD
            .iter()
            .map(|line| {
                let key = |&(digit, letters): &(&'static str, &str)| {
                    let mut inside = vec![text(digit).text_size(if digit == "*" { 38.0 } else { 32.0 })];
                    if !letters.is_empty() {
                        inside.push(text(letters).text_size(10.0).color(Role::OnSurfaceDim).bold());
                    }
                    cell(inside).fill(Role::Veil, Radius::Full).on_tap(Msg::Digit(digit))
                };
                pad_row(line.iter().map(key).collect())
            })
            .collect();
        // The call key in the middle; delete to its right once there is something to delete.
        let call = cell(vec![text("Call").text_size(19.0).color(Role::OnPositive).bold()]);
        let delete = match self.typed.is_empty() {
            true => cell(vec![]),
            false => cell(vec![text("Delete").text_size(15.0).bold()]).on_tap(Msg::Delete),
        };
        let call = call.fill(Role::Positive, Radius::Full).on_tap(Msg::Call);
        keys.push(pad_row(vec![cell(vec![]), call, delete]));
        // The keys on one pane of glass.
        let pad = column(keys).spacing(14.0).padding_each(0.0, 18.0, 0.0, 18.0).fill(Role::Surface, Radius::Xl);
        column(vec![shown, pad]).spacing(14.0).padding_each(0.0, 0.0, 0.0, 10.0).grow(1.0)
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

pub fn main() {
    lumenapp::kit::main("phone", Phone::default());
}
