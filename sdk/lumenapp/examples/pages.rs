//! A list whose rows open into their pages (D122, D125), under a glass bar: `cargo build -p lumenapp --example pages`,
//! then on the PC `cargo run -p shell --features dev -- --host --app Pages=target/debug/examples/pages`.

use lumenapp::kit::*;
use lumenapp::{Radius, Role, TextRole};

/// The row whose page is open.
struct Pages(Option<u64>);

fn row_of(i: u64) -> View<Option<u64>> {
    let words = column(vec![
        text(format!("Row {i}")).style(TextRole::Subheading),
        text("Opens into its page").style(TextRole::Caption).color(Role::OnSurfaceDim),
    ]);
    words.spacing(4.0).padding(16.0).fill(Role::Surface, Radius::L).on_tap(Some(i)).key(i).morph(i)
}

fn page_of(i: u64) -> View<Option<u64>> {
    let part = |n: u64| {
        let words = text(format!("Part {n} of what row {i} is about, on a pane of its own."));
        column(vec![words]).padding(14.0).fill(Role::Surface, Radius::M)
    };
    let mut all = vec![
        text(format!("Row {i}")).style(TextRole::Heading),
        text("The page opened out of its row and closes into it. The list is where it was."),
    ];
    all.extend((1..6).map(part));
    all.extend([spacer(), main_button("Close", None)]);
    column(all).spacing(12.0).padding(16.0).fill(Role::Surface, Radius::Xl).morph(i)
}

impl App for Pages {
    type Msg = Option<u64>;

    fn view(&self, _room: (f32, f32)) -> View<Option<u64>> {
        let foot = bar(vec![text("Thirty rows").style(TextRole::Subheading)]);
        let list = under_bars(None, (1..31).map(row_of).collect(), Some(foot));
        pages([Some(list), self.0.map(page_of)].into_iter().flatten().collect())
    }

    fn update(&mut self, open: Option<u64>, _: &mut Sys) -> std::io::Result<()> {
        self.0 = open;
        Ok(())
    }
}

fn main() {
    lumenapp::kit::main("pages", Pages(None));
}
