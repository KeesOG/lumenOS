//! The first Lumen app (D49 (1)): a counter. It runs in its own sandbox and reaches the system only through the
//! connection it is handed; the system draws and animates what it describes.

use lumenapp::{Align, App, Card, Count, Event, Layout, ROOT, Role, TextRole, data};

/// What a tap on "Add" adds, by the step chosen.
const STEPS: [u32; 3] = [1, 2, 5];

fn tapped(n: u32) -> String {
    if n == 1 { "Tapped once".to_string() } else { format!("Tapped {n} times") }
}

/// The count and step kept when the app was last out of sight; a first start, or a broken file: from nothing.
fn saved() -> (u32, usize) {
    let bytes = data::read("count", 64).ok().flatten().unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let mut words = text.split(' ');
    let n = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
    let step = words.next().and_then(|w| w.parse().ok()).filter(|s| *s < STEPS.len()).unwrap_or(0);
    (n, step)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("hello: {e}");
        std::process::exit(1);
    }
}

fn run() -> std::io::Result<()> {
    let mut app = App::connect("hello")?;
    let col = app.column(ROOT)?;
    app.layout(
        col,
        Layout {
            cross: 3,
            padding: [24.0, 28.0, 24.0, 24.0],
            spacing: 14.0,
            height_kind: 2,
            height: 1.0,
            ..Default::default()
        },
    )?;
    // Everything names the system style (D110): the user's theme and text size apply with no code here.
    app.styled(col, "Hello from an app", TextRole::Title)?;
    let note = app.node(col)?;
    let about = "A separate process in its own sandbox, drawn by the system in the user's style.";
    app.label_style(note, about, TextRole::Body, Role::OnSurfaceDim, Align::Start)?;
    // The count is this app's picture: a size of its own, in the system's text colour.
    let count = app.text(col, "Tapped 0 times", 44.0)?;
    app.accent_button(col, "Add", 1)?;
    // How much a tap adds: three choices side by side, the one in use drawn selected by the system.
    let steps_row = app.row(col, 10.0)?;
    let mut steps = vec![];
    for (i, k) in STEPS.iter().enumerate() {
        let b = app.button(steps_row, &format!("+{k}"), 10 + i as u32)?;
        app.layout(
            b,
            Layout { cross: 1, main: 1, height_kind: 1, height: 56.0, width_kind: 2, width: 1.0, ..Default::default() },
        )?;
        steps.push(b);
    }
    // Reset does nothing at 0: the system shows it out of reach and lets no tap through.
    let reset = app.button(col, "Reset", 2)?;
    // A card on the home for five minutes: the system draws it and counts, also when this app has ended.
    app.button(col, "Card on the home", 3)?;
    let (mut n, mut step) = saved();
    let show_state = |app: &mut App, n: u32, step: usize| -> std::io::Result<()> {
        for (i, b) in steps.iter().enumerate() {
            app.state(*b, false, i == step)?;
        }
        app.state(reset, n == 0, false)
    };
    app.set_text(count, &tapped(n), 44.0)?;
    show_state(&mut app, n, step)?;
    app.commit()?;
    loop {
        match app.wait()? {
            Event::Tapped(1) => n = n.saturating_add(STEPS.get(step).copied().unwrap_or(1)),
            Event::Tapped(2) => n = 0,
            Event::Tapped(t @ 10..=12) => step = (t - 10) as usize,
            Event::Tapped(3) => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let end = now.saturating_add(5 * 60);
                app.card(Some(&Card {
                    title: "Five minutes",
                    text: &tapped(n),
                    until: end,
                    count: Count::Down(end),
                    ..Default::default()
                }))?;
                continue;
            }
            // Out of sight: what an app wants to find again is saved here (D139).
            Event::Hidden => {
                let _ = data::write("count", format!("{n} {step}").as_bytes());
                continue;
            }
            Event::Shown => continue,
            Event::Tapped(_) | Event::Granted { .. } | Event::Denied(_) | Event::Surface(_) | Event::Frame(_) => {
                continue;
            }
            Event::Close => return Ok(()),
        }
        app.set_text(count, &tapped(n), 44.0)?;
        // The count grows a little with each tap: the system animates the change.
        app.look(count, 1.0, 1.0 + (n.min(10) as f32) * 0.01)?;
        show_state(&mut app, n, step)?;
        app.commit()?;
    }
}
