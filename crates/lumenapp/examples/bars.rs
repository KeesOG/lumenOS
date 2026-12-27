//! Glass bars over a long list (D121, D125): `cargo build -p lumenapp --example bars`, then on the PC
//! `cargo run -p shell --features dev -- --host --app Bars=target/debug/examples/bars`.

use lumenapp::kit::*;
use lumenapp::{Radius, Role, TextRole};

struct Bars {
    chosen: usize,
}

impl App for Bars {
    type Msg = usize;

    fn view(&self, _room: (f32, f32)) -> View<usize> {
        let colours = [Role::Surface, Role::Accent, Role::Surface, Role::Warning, Role::Surface, Role::Positive];
        let inks =
            [Role::OnSurface, Role::OnAccent, Role::OnSurface, Role::OnWarning, Role::OnSurface, Role::OnPositive];
        let rows = (0..40usize).map(|i| {
            let ink = inks.get(i % inks.len()).copied().unwrap_or(Role::OnSurface);
            let words = column(vec![
                text(format!("Row {}", i + 1)).style(TextRole::Subheading).color(ink),
                text("What passes under a bar shows through it").style(TextRole::Caption).color(ink),
            ]);
            let colour = colours.get(i % colours.len()).copied().unwrap_or(Role::Surface);
            words.spacing(4.0).padding(16.0).fill(colour, Radius::L).on_tap(i).key(i as u64)
        });
        let top = bar(vec![text("Forty rows").style(TextRole::Subheading).width(Size::Grow(1.0))]);
        let note = text(format!("Row {} chosen", self.chosen + 1)).style(TextRole::Label).width(Size::Grow(1.0));
        let foot = bar(vec![note, main_button("First", 0).size(96.0, 48.0)]);
        under_bars(Some(top), rows.collect(), Some(foot))
    }

    fn update(&mut self, row: usize, _: &mut Sys) -> std::io::Result<()> {
        self.chosen = row;
        Ok(())
    }
}

fn main() {
    lumenapp::kit::main("bars", Bars { chosen: 0 });
}
