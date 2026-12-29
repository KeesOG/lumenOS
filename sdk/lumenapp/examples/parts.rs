//! The parts of D126 in one small app, with choices and a chart under its second tab: a large title that folds into a glass bar, a glass tab bar, a sheet that opens
//! out of its button, a menu on a long press. `cargo build -p lumenapp --example parts`, then on the PC
//! `cargo run -p shell --features dev -- --host --app Notes=target/debug/examples/parts`.

use lumenapp::kit::*;
use lumenapp::{Align, Radius, Role, TextRole};

#[derive(Clone, Debug)]
enum Do {
    Tab(usize),
    Sheet(bool),
    Menu(Option<u64>),
    Add,
    Double(u64),
    Remove(u64),
    Week(usize),
    Bar(usize),
}

struct Notes {
    tab: usize,
    sheet: bool,
    menu: Option<u64>,
    notes: Vec<u64>,
    next: u64,
    week: usize,
    bar: Option<usize>,
}

/// The button that opens the sheet, as a thing; the notes are 1, 2, 3…
const NEW: u64 = 1 << 32;

fn note(i: u64) -> View<Do> {
    let words = column(vec![
        text(format!("Note {i}")).style(TextRole::Subheading),
        text("Hold it for what can be done with it").style(TextRole::Caption).color(Role::OnSurfaceDim),
    ]);
    words.spacing(4.0).padding(16.0).fill(Role::Surface, Radius::L)
}

impl App for Notes {
    type Msg = Do;

    fn view(&self, _room: (f32, f32)) -> View<Do> {
        let foot = tabs(&["All", "Written", "Bin"], self.tab, Do::Tab);
        let content = match self.tab {
            0 => self.notes.iter().map(|&i| note(i).key(i).morph(i).on_long(Do::Menu(Some(i)))).collect(),
            1 => {
                let days = [[3.0, 1.0, 0.0, 6.0, 2.0, 4.0, 5.0], [1.0, 0.0, 2.0, 2.0, 7.0, 0.0, 3.0]][self.week];
                let words = match self.bar {
                    Some(b) => format!("{} notes on day {}", days[b], b + 1),
                    None => format!("{} notes in the week", days.iter().sum::<f32>()),
                };
                let chart = column(vec![text(words), chart(&days, self.bar, 104.0, Do::Bar)]);
                vec![
                    choices(&["This week", "Last week"], self.week, Do::Week).key(1 << 41),
                    chart.spacing(8.0).padding(16.0).fill(Role::Surface, Radius::L).key(1 << 42),
                ]
            }
            _ => vec![text("Nothing here yet").color(Role::OnSurfaceDim).key(1 << 40)],
        };
        let new = text("New").style(TextRole::Subheading).align(Align::Center);
        let new = column(vec![new]).main(Main::Center).size(84.0, 48.0).fill(Role::Veil, Radius::Full);
        let page = titled("Notes", vec![new.on_tap(Do::Sheet(true)).morph(NEW)], content, Some(foot));
        let card = self.sheet.then(|| {
            let words = text("The sheet opened out of its button. Pull it down, or tap beside it, and it goes back.");
            let title = text("A new note").style(TextRole::Heading);
            card_over(vec![title, words, main_button("Add it", Do::Add)]).morph(NEW)
        });
        let about = self.menu.map(|i| {
            let acts = [("Make a copy", Do::Double(i)), ("Remove", Do::Remove(i))];
            About { thing: i, lifted: note(i), acts: acts.map(|(w, m)| (w.to_string(), m)).to_vec() }
        });
        menu(sheet(page, card, Do::Sheet(false)), about, Do::Menu(None))
    }

    fn update(&mut self, m: Do, _: &mut Sys) -> std::io::Result<()> {
        match m {
            Do::Tab(i) => self.tab = i,
            Do::Week(i) => (self.week, self.bar) = (i, None),
            Do::Bar(i) => self.bar = (self.bar != Some(i)).then_some(i),
            Do::Sheet(open) => self.sheet = open,
            Do::Menu(i) => self.menu = i,
            Do::Add => {
                self.notes.insert(0, self.next);
                (self.next, self.sheet) = (self.next + 1, false);
            }
            Do::Double(i) => {
                let at = self.notes.iter().position(|n| *n == i).map_or(0, |p| p + 1);
                self.notes.insert(at, self.next);
                (self.next, self.menu) = (self.next + 1, None);
            }
            Do::Remove(i) => {
                self.notes.retain(|n| *n != i);
                self.menu = None;
            }
        }
        Ok(())
    }
}

pub fn main() {
    let notes = (1..21).collect();
    let n = Notes { tab: 0, sheet: false, menu: None, notes, next: 21, week: 0, bar: None };
    lumenapp::kit::main("notes", n);
}
