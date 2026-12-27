//! Messages: an installed app (A3) on the app kit (D125). The conversations (none until the telephony service runs,
//! M4) and a new message: who to, from a number pad. Typing the text needs a keyboard for apps (the app protocol has
//! no text field yet); until then the compose screen says so.

use lumenapp::kit::*;
use lumenapp::{Align, WHITE};

const PAD: [[&str; 3]; 4] = [["1", "2", "3"], ["4", "5", "6"], ["7", "8", "9"], ["+", "0", "#"]];
const MAX: usize = 24;
const BLUE: u32 = 0x2f86_f2ff;
const CARD: u32 = 0xffff_ff1c;
const KEY_FILL: u32 = 0xffff_ff24;
const DIM: u32 = 0xffff_ffa0;
const FAINT: u32 = 0xffff_ff60;

/// A new message being written.
#[derive(Default)]
struct New {
    to: String,
    sent: bool,
}

/// The conversations, or a new message over them.
#[derive(Default)]
struct Messages {
    new: Option<New>,
}

#[derive(Clone, Copy)]
enum Msg {
    New,
    Cancel,
    Delete,
    Send,
    Key(&'static str),
}

/// A rounded button that shares its row.
fn wide(words: &str, fill: u32, m: Msg) -> View<Msg> {
    column(vec![text(words).text_size(17.0).color(WHITE).bold()])
        .cross(Cross::Center)
        .main(Main::Center)
        .grow(1.0)
        .fill(fill, 26.0)
        .on_tap(m)
}

/// A row 56 units high, its cells side by side.
fn band(cells: Vec<View<Msg>>) -> View<Msg> {
    row(cells).cross(Cross::Center).main(Main::Center).height(Size::Fixed(56.0)).spacing(12.0)
}

fn line(words: &str, size: f32, colour: u32) -> View<Msg> {
    text(words).text_size(size).color(colour).align(Align::Center)
}

/// The conversation list: none yet.
fn list() -> Vec<View<Msg>> {
    let empty = column(vec![
        line("No messages yet", 24.0, WHITE).bold(),
        line("Texts you send and get show up here once the mobile network service runs.", 15.0, DIM),
    ]);
    let empty = empty.main(Main::Center).spacing(10.0).padding_each(30.0, 0.0, 30.0, 0.0).grow(1.0);
    vec![empty, band(vec![wide("New message", BLUE, Msg::New)])]
}

/// A new message: who to (the number pad), the text (not yet: no keyboard for apps), send.
fn compose(new: &New) -> Vec<View<Msg>> {
    let number = match new.to.as_str() {
        "" => text("a phone number").color(FAINT),
        to => text(to).color(WHITE),
    };
    let delete = column(vec![text("Delete").text_size(15.0).color(WHITE).bold()]);
    let to = row(vec![
        text("To").text_size(17.0).color(DIM).bold(),
        number.text_size(20.0).width(Size::Grow(1.0)),
        delete.cross(Cross::Center).main(Main::Center).size(80.0, 60.0).on_tap(Msg::Delete),
    ]);
    let to = to.cross(Cross::Center).height(Size::Fixed(60.0)).spacing(12.0).padding_each(18.0, 0.0, 12.0, 0.0);
    let hint = match new.sent {
        true => line("No mobile network service yet: texts come next", 15.0, DIM),
        false => line("Typing a message needs the keyboard for apps: it comes with texting.", 15.0, FAINT),
    };
    let body = column(vec![hint]).main(Main::Center).padding_each(18.0, 12.0, 18.0, 12.0).grow(1.0);
    let key = |k: &&'static str| {
        let face = column(vec![text(*k).text_size(26.0).color(WHITE)]).cross(Cross::Center).main(Main::Center);
        face.grow(1.0).fill(KEY_FILL, 20.0).on_tap(Msg::Key(k))
    };
    let mut parts = vec![to.fill(CARD, 18.0), body.fill(CARD, 18.0)];
    parts.extend(PAD.iter().map(|keys| band(keys.iter().map(key).collect())));
    let send = wide("Send", BLUE, Msg::Send).disabled(new.to.is_empty());
    parts.push(band(vec![wide("Cancel", KEY_FILL, Msg::Cancel), send]));
    parts
}

impl App for Messages {
    type Msg = Msg;

    fn view(&self, _room: (f32, f32)) -> View<Msg> {
        // Two screens: each its own key, so the one goes as a whole and the other comes.
        let (key, parts) = match &self.new {
            None => (1, list()),
            Some(new) => (2, compose(new)),
        };
        stack(vec![column(parts).spacing(12.0).padding_each(18.0, 6.0, 18.0, 26.0).grow(1.0).key(key)]).grow(1.0)
    }

    fn update(&mut self, m: Msg, _: &mut Sys) -> std::io::Result<()> {
        match (m, &mut self.new) {
            (Msg::New, _) => self.new = Some(New::default()),
            (Msg::Cancel, _) => self.new = None,
            (Msg::Send, Some(new)) => new.sent = true,
            (Msg::Delete, Some(new)) => {
                new.to.pop();
                new.sent = false;
            }
            (Msg::Key(k), Some(new)) if new.to.len() < MAX => {
                new.to.push_str(k);
                new.sent = false;
            }
            _ => {}
        }
        Ok(())
    }
}

fn main() {
    lumenapp::kit::main("messages", Messages::default());
}
