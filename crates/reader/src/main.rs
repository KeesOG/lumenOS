//! A sample app (D64) on the app kit (D125): reads a file the user picks. It never names a path. It asks, the system
//! shows its own picker, and only the file the user taps is handed over, open for reading. It remembers the last
//! file's name in its own data folder.

use lumenapp::kit::*;
use lumenapp::{Event, Radius, Role, TextRole, data};
use std::io::Read;

/// The most text shown (bytes), and the longest piece of it given to the system as one text.
const SHOW: u64 = 32 * 1024;
const PIECE: usize = 1000;

/// The text in pieces: its paragraphs, a long one cut between words. At most 400 (a file of empty lines).
fn pieces(t: &str) -> Vec<&str> {
    let mut out = vec![];
    for mut line in t.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
        while line.len() > PIECE {
            let end = (0..=PIECE).rev().find(|&i| line.is_char_boundary(i)).unwrap_or(0);
            let end = line.get(..end).and_then(|s| s.rfind(' ')).filter(|&i| i > 0).unwrap_or(end);
            let Some((a, b)) = line.split_at_checked(end).filter(|_| end > 0) else { break };
            out.push(a);
            line = b.trim_start();
        }
        out.push(line);
    }
    out.truncate(400);
    out
}

struct Reader {
    note: String,
    text: Option<String>,
    asks: u32,
}

impl App for Reader {
    /// The one button.
    type Msg = ();

    fn view(&self, _room: (f32, f32)) -> View<()> {
        // The text scrolls in a pane of glass, under the bar at its foot. (The pane stays where it is.)
        let page = match &self.text {
            Some(t) => {
                let lines = pieces(t).into_iter().map(|p| text(p).style(TextRole::BodyLarge)).collect();
                column(lines).spacing(12.0).padding_each(12.0, 8.0, 12.0, 0.0).key(1)
            }
            None => text("Pick a file: only that one is handed to this app.").color(Role::OnSurfaceDim),
        };
        let open = main_button("Open a file", ()).size(148.0, 48.0);
        let note = text(self.note.as_str()).style(TextRole::Label).width(Size::Grow(1.0));
        let screen = column(vec![under_bars(None, vec![page], Some(bar(vec![note, open])))]).grow(1.0);
        match self.text {
            Some(_) => screen.padding(8.0).fill(Role::Surface, Radius::Xl),
            None => screen,
        }
    }

    fn update(&mut self, _: (), sys: &mut Sys) -> std::io::Result<()> {
        self.asks += 1;
        sys.ask_file(self.asks, "Reader shows the text of the file you choose.")
    }

    fn event(&mut self, e: Event, _: &mut Sys) -> std::io::Result<()> {
        match e {
            Event::Granted { file, name, .. } => {
                let mut bytes = vec![];
                file.take(SHOW).read_to_end(&mut bytes)?;
                self.text = Some(String::from_utf8_lossy(&bytes).into_owned());
                let _ = data::write("last", name.as_bytes());
                self.note = name;
            }
            Event::Denied(_) => self.note = "Nothing was picked.".into(),
            _ => {}
        }
        Ok(())
    }
}

fn main() {
    let last = data::read("last", 256).ok().flatten().map(|b| String::from_utf8_lossy(&b).into_owned());
    let note = match last {
        Some(n) => format!("Last read: {n}"),
        None => "No file yet".into(),
    };
    lumenapp::kit::main("reader", Reader { note, text: None, asks: 0 });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_between_words_and_nothing_of_it_is_lost() {
        let long = "één woord ".repeat(400);
        let t = format!("first\n\n{long}\n{}", "x".repeat(2500));
        let p = pieces(&t);
        assert!(p.len() > 6 && p.iter().all(|p| p.len() <= PIECE && !p.is_empty()));
        let bare = |s: &str| s.split_whitespace().collect::<String>();
        assert_eq!(bare(&p.concat()), bare(&t));
        assert!(pieces("\n\n").is_empty() && pieces(&"a\n".repeat(9000)).len() == 400);
    }
}
