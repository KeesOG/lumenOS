//! Messages: an installed app (A3) on the app kit (D125). The conversations (none until the telephony service runs,
//! M4) and a new message: who to and its text, both typed on the system's keyboard.

use lumenapp::kit::*;
use lumenapp::{Align, Enter, Radius, Role, TextRole};

/// Most bytes of a phone number.
const MAX: u32 = 24;
/// The new message as a thing: its button and its page.
const NEW: u64 = 1;
const TO: u64 = 2;
const TEXT: u64 = 3;

/// A new message being written.
#[derive(Default)]
struct New {
    to: String,
    text: String,
    /// The keyboard goes on to the text.
    next: bool,
    sent: bool,
}

/// The conversations, or a new message over them.
#[derive(Default)]
struct Messages {
    new: Option<New>,
}

#[derive(Clone)]
enum Msg {
    New,
    Cancel,
    To(Typed),
    Text(Typed),
    Send,
}

/// A row 56 units high, its cells side by side.
fn band(cells: Vec<View<Msg>>) -> View<Msg> {
    row(cells).cross(Cross::Center).main(Main::Center).height(Size::Fixed(56.0)).spacing(12.0)
}

fn line(words: &str, size: f32, colour: Role) -> View<Msg> {
    text(words).text_size(size).color(colour).align(Align::Center)
}

/// The conversation list: none yet.
fn list() -> Vec<View<Msg>> {
    let empty = column(vec![
        line("No messages yet", 24.0, Role::OnSurface).bold(),
        line("Texts you send and get show up here once the mobile network service runs.", 15.0, Role::OnSurfaceDim),
    ]);
    let empty = empty.main(Main::Center).spacing(10.0).padding_each(30.0, 0.0, 30.0, 0.0).grow(1.0);
    vec![empty, main_button("New message", Msg::New).morph(NEW)]
}

/// A new message: who to, the text over all the room there is, send.
fn compose(new: &New) -> Vec<View<Msg>> {
    let to = field(&new.to, "Phone number", Msg::To).digits().enter(Enter::Next).limit(MAX).focus(!new.next).key(TO);
    let words = field(&new.text, "Message", Msg::Text).many().focus(new.next).key(TEXT);
    let share = Size::Grow(1.0);
    let send = main_button("Send", Msg::Send).disabled(new.to.is_empty() || new.text.is_empty()).width(share);
    let mut all = vec![
        text("New message").style(TextRole::Heading),
        to,
        column(vec![words]).scroll().grow(1.0),
        band(vec![button("Cancel", Msg::Cancel).width(share), send]),
    ];
    if new.sent {
        all.insert(3, line("Not sent: there is no mobile network service yet", 15.0, Role::OnSurfaceDim));
    }
    all
}

impl App for Messages {
    type Msg = Msg;

    fn view(&self, _room: (f32, f32)) -> View<Msg> {
        // The new message opens out of its button, over the conversations, and closes into it.
        let page = |parts| column(parts).spacing(12.0).grow(1.0);
        let mut open = vec![page(list()).padding_each(0.0, 6.0, 0.0, 10.0)];
        if let Some(new) = &self.new {
            open.push(page(compose(new)).padding(12.0).fill(Role::Surface, Radius::Xl).morph(NEW));
        }
        pages(open)
    }

    fn update(&mut self, m: Msg, _: &mut Sys) -> std::io::Result<()> {
        match (m, &mut self.new) {
            (Msg::New, _) => self.new = Some(New::default()),
            (Msg::Cancel, _) => self.new = None,
            (Msg::Send, Some(new)) => new.sent = true,
            (Msg::To(t), Some(new)) => (new.to, new.next, new.sent) = (t.text, t.enter, false),
            (Msg::Text(t), Some(new)) => (new.text, new.sent) = (t.text, false),
            _ => {}
        }
        Ok(())
    }
}

pub fn main() {
    lumenapp::kit::main("messages", Messages::default());
}
