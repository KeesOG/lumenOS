//! A sample app (D64) on the app kit (D125): reads a file the user picks. It never names a path. It asks, the system
//! shows its own picker, and only the file the user taps is handed over, open for reading. It remembers the last
//! file's name in its own data folder.

use lumenapp::kit::*;
use lumenapp::{Event, Radius, Role, TextRole, data};
use std::io::Read;

/// The most text shown (bytes).
const SHOW: u64 = 2048;

struct Reader {
    note: String,
    text: Option<String>,
    asks: u32,
}

impl App for Reader {
    /// The one button.
    type Msg = ();

    fn view(&self, _room: (f32, f32)) -> View<()> {
        let body = match &self.text {
            // On a pane of glass; a long one scrolls in it.
            Some(t) => {
                let page = column(vec![text(t.as_str()).style(TextRole::BodyLarge)]).scroll().padding(18.0).grow(1.0);
                column(vec![page]).fill(Role::Surface, Radius::Xl).grow(1.0).key(1)
            }
            None => spacer(),
        };
        // (The shell's --pick script taps the button: node 5 of the first screen.)
        column(vec![
            text("Read a file").style(TextRole::Heading),
            text(self.note.as_str()).color(Role::OnSurfaceDim),
            body,
            main_button("Open a file", ()),
        ])
        .spacing(14.0)
        .padding_each(0.0, 10.0, 0.0, 14.0)
        .grow(1.0)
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
        None => "Pick a file: only that one is handed to this app.".into(),
    };
    lumenapp::kit::main("reader", Reader { note, text: None, asks: 0 });
}
