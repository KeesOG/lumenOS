//! The first Lumen app (D49 (1)): a counter, as the kit has it (D125): a state, what the screen is for it, and what
//! a tap changes. It runs in its own sandbox; the system draws and animates what it describes.

use lumenapp::kit::*;
use lumenapp::{Card, Count, Event, Role, TextRole, data};

/// What a tap on "Add" adds, by the step chosen.
const STEPS: [u32; 3] = [1, 2, 5];

struct Hello {
    count: u32,
    step: u32,
}

#[derive(Clone, Copy)]
enum Msg {
    Add,
    Step(u32),
    Reset,
    Card,
}

fn tapped(n: u32) -> String {
    if n == 1 { "Tapped once".to_string() } else { format!("Tapped {n} times") }
}

/// The count and step kept when the app was last out of sight; a first start, or a broken file: from nothing.
fn saved() -> Hello {
    let bytes = data::read("count", 64).ok().flatten().unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let mut words = text.split(' ');
    let count = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
    let step = words.next().and_then(|w| w.parse().ok()).filter(|s| STEPS.contains(s)).unwrap_or(1);
    Hello { count, step }
}

impl App for Hello {
    type Msg = Msg;

    fn view(&self, _room: (f32, f32)) -> View<Msg> {
        let about = "A separate process in its own sandbox, drawn by the system in the user's style.";
        // How much a tap adds: three choices side by side, the one in use drawn selected by the system.
        let steps =
            STEPS.map(|s| button(format!("+{s}"), Msg::Step(s)).width(Size::Grow(1.0)).selected(s == self.step));
        column(vec![
            // Everything names the system style (D110): the user's theme and text size apply with no code here.
            text("Hello from an app").style(TextRole::Title),
            text(about).color(Role::OnSurfaceDim),
            // The count is this app's picture: a size of its own, growing a little with each tap.
            text(tapped(self.count)).text_size(44.0).scale(1.0 + self.count.min(10) as f32 * 0.01),
            main_button("Add", Msg::Add),
            row(steps.into()).spacing(10.0),
            // Reset does nothing at 0: the system shows it out of reach and lets no tap through.
            button("Reset", Msg::Reset).disabled(self.count == 0),
            button("Card on the home", Msg::Card),
        ])
        .spacing(14.0)
        .padding_each(24.0, 28.0, 24.0, 24.0)
        .grow(1.0)
    }

    fn update(&mut self, m: Msg, sys: &mut Sys) -> std::io::Result<()> {
        match m {
            Msg::Add => self.count = self.count.saturating_add(self.step),
            Msg::Step(s) => self.step = s,
            Msg::Reset => self.count = 0,
            // A card on the home for five minutes: the system draws it and counts, also when this app has ended.
            Msg::Card => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let end = now.saturating_add(5 * 60);
                let text = tapped(self.count);
                let count = Count::Down(end);
                sys.card(Some(&Card { title: "Five minutes", text: &text, until: end, count, progress: None }))?;
            }
        }
        Ok(())
    }

    fn event(&mut self, e: Event, _: &mut Sys) -> std::io::Result<()> {
        // Out of sight: what an app wants to find again is saved here (D139).
        if let Event::Hidden = e {
            let _ = data::write("count", format!("{} {}", self.count, self.step).as_bytes());
        }
        Ok(())
    }
}

fn main() {
    lumenapp::kit::main("hello", saved());
}
