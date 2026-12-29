//! Typing into an app (N1, D155): the keyboard under the open app's page, and the text field it is on. The shell holds
//! the text while it is typed and tells the app what it became; the clipboard stays here, so an app has only what the
//! owner pastes into it. What was cut or copied is gone when the shell starts anew.

use crate::home::Msg;
use crate::keyboard::{Key, Keyboard, Page, Shift};
use ui::{Cross, Drag, FontRef, Main, Phase, Press, Size, View, column, row, text};

/// Most bytes of a field's text.
pub const MAX_FIELD: usize = 16 << 10;
/// How far down (units) or how fast (units per second) the keyboard is dragged to go away.
const AWAY: (f32, f32) = (70.0, 500.0);
const SHEET: u64 = 7600;

/// What a field is like, as its app says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub text: String,
    pub hint: String,
    pub many: bool,
    pub enter: u8,
    pub limit: usize,
    pub focus: bool,
    pub secret: bool,
    pub digits: bool,
    /// The number of the last change to it the app was told.
    pub seq: u32,
}

/// What is done with the words marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Cut,
    Copy,
    Paste,
    All,
}

/// What the app is told.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Typed { id: u32, text: String, seq: u32, enter: bool },
    Key { kind: u8, text: String },
}

/// The keyboard up for an app.
#[derive(Clone, Debug, PartialEq)]
pub struct Typing {
    pub tile: usize,
    /// The field it is on; none: the app draws its own text and gets the keys.
    pub id: Option<u32>,
    pub field: Field,
    /// Where the next letter goes (a byte of the text, between two characters).
    pub cursor: usize,
    /// The other end of the words marked.
    pub mark: Option<usize>,
    /// The row to cut, copy and paste with is up.
    pub menu: bool,
    pub keyboard: Keyboard,
    /// How far down a finger has dragged the keyboard.
    pub down: f32,
}

/// The messages that tell an app `out`, noted in its `tree`: of a field several keys changed since it was last told, how it
/// is now.
pub fn said(out: Vec<Out>, tree: &mut crate::remote::Tree) -> Vec<appproto::Msg> {
    let mut left = out.into_iter().peekable();
    let mut all = vec![];
    while let Some(o) = left.next() {
        match o {
            Out::Typed { id, enter: false, .. } if matches!(left.peek(), Some(Out::Typed { id: next, .. }) if *next == id) =>
                {}
            Out::Typed { id, text, seq, enter } => {
                tree.typed(id, &text, seq);
                all.push(appproto::Msg::Typed(appproto::Typed { id, text, seq, enter }));
            }
            Out::Key { kind, text } => all.push(appproto::Msg::Key(appproto::Key { kind, text })),
        }
    }
    all
}

/// The word on Enter.
fn word(enter: u8, many: bool) -> &'static str {
    match enter {
        _ if many => "⏎",
        1 => "Next",
        2 => "Search",
        3 => "Send",
        4 => "Go",
        5 => "Add",
        _ => "Done",
    }
}

/// The nearest place between two characters of `s` at or before `at`.
fn whole(s: &str, at: usize) -> usize {
    (0..=at.min(s.len())).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0)
}

impl Typing {
    pub fn new(tile: usize, id: Option<u32>, field: Field) -> Typing {
        let cursor = field.text.len();
        let mut t =
            Typing { tile, id, field, cursor, mark: None, menu: false, keyboard: Keyboard::default(), down: 0.0 };
        if t.field.digits {
            t.keyboard.press(Key::Page(Page::Symbols), &mut String::new(), 0);
        }
        t.capital();
        t
    }

    /// What is drawn for the text: itself, or dots.
    pub fn shown(f: &Field) -> String {
        if f.secret { "•".repeat(f.text.chars().count()) } else { f.text.clone() }
    }

    /// A byte of the text as a byte of what is drawn, and back.
    pub fn drawn(&self, at: usize) -> usize {
        let Some(before) = self.field.text.get(..at).filter(|_| self.field.secret) else { return at };
        before.chars().count() * '•'.len_utf8()
    }

    fn meant(&self, drawn: usize) -> usize {
        if !self.field.secret {
            return whole(&self.field.text, drawn);
        }
        let n = drawn / '•'.len_utf8();
        self.field.text.char_indices().nth(n).map_or(self.field.text.len(), |c| c.0)
    }

    /// The words marked, from and to.
    pub fn marked(&self) -> Option<(usize, usize)> {
        let m = self.mark.filter(|m| *m != self.cursor)?;
        Some((m.min(self.cursor), m.max(self.cursor)))
    }

    /// A number that changes when the cursor may be somewhere else on the page.
    pub fn stands(&self) -> u64 {
        u64::from(self.field.seq) << 32 | self.cursor as u64
    }

    /// Puts `s` where the cursor is, in place of what is marked, as much as there is room for.
    fn put(&mut self, s: &str) {
        let (from, to) = self.marked().unwrap_or((self.cursor, self.cursor));
        let text = &mut self.field.text;
        let room = self.field.limit.min(MAX_FIELD).saturating_sub(text.len() - (to - from));
        let s: String = s.chars().filter(|c| !c.is_control() || (*c == '\n' && self.field.many)).collect();
        let s = s.get(..whole(&s, room)).unwrap_or_default();
        text.replace_range(from..to, s);
        (self.cursor, self.mark) = (from + s.len(), None);
    }

    /// Shift for the first letter of a sentence, where sentences are written.
    fn capital(&mut self) {
        if self.keyboard.shift == Shift::Lock
            || self.field.secret
            || self.field.digits
            || matches!(self.field.enter, 2 | 4)
            || self.id.is_none()
        {
            return;
        }
        let before = self.field.text.get(..self.cursor).unwrap_or_default();
        let ended = before.trim_end_matches(' ');
        let first = ended.is_empty()
            || before.ends_with('\n')
            || ended.len() < before.len() && ended.ends_with(['.', '!', '?']);
        self.keyboard.shift = if first { Shift::Once } else { Shift::Off };
    }

    /// What the app hears of a change.
    fn told(&mut self, enter: bool) -> Option<Out> {
        self.field.seq = self.field.seq.wrapping_add(1);
        Some(Out::Typed { id: self.id?, text: self.field.text.clone(), seq: self.field.seq, enter })
    }

    /// A key of the keyboard: what the app hears of it, and whether the keyboard has done its work.
    pub fn press(&mut self, k: Key) -> (Option<Out>, bool) {
        if let Key::Shift | Key::Page(_) = k {
            self.keyboard.press(k, &mut String::new(), 0);
            return (None, false);
        }
        self.menu = false;
        // (The keyboard says which letter it is, with its shift.)
        let mut made = String::new();
        self.keyboard.press(k, &mut made, 1);
        if self.id.is_none() {
            let kind = match k {
                Key::Back => 1,
                Key::Enter => 2,
                _ => 0,
            };
            return (Some(Out::Key { kind, text: made }), false);
        }
        match k {
            Key::Enter if self.field.many => self.put("\n"),
            Key::Enter => return (self.told(true), !matches!(self.field.enter, 1 | 3 | 5)),
            Key::Back => {
                if self.marked().is_none() {
                    let before = self.field.text.get(..self.cursor).unwrap_or_default();
                    let Some(c) = before.chars().next_back() else { return (None, false) };
                    self.mark = Some(self.cursor - c.len_utf8());
                }
                self.put("");
            }
            _ => self.put(&made),
        }
        self.capital();
        (self.told(false), false)
    }

    /// A finger on the text, at this byte of what is drawn.
    pub fn finger(&mut self, drawn: usize, how: Press) {
        let at = self.meant(drawn);
        (self.cursor, self.mark, self.menu) = (at, None, how == Press::Long);
        if how == Press::Long {
            // The word there.
            let text = &self.field.text;
            let part = |c: char| c.is_alphanumeric() || c == '\'' || c == '_' || self.field.secret;
            let (before, after) = text.split_at_checked(at).unwrap_or((text, ""));
            let from = before.char_indices().rev().take_while(|c| part(c.1)).last().map_or(at, |c| c.0);
            let to = after.char_indices().find(|c| !part(c.1)).map_or(text.len(), |c| at + c.0);
            if to > from {
                (self.mark, self.cursor) = (Some(from), to);
            }
        }
        self.capital();
    }

    /// The first or the last end of the marked words, dragged to this byte of what is drawn. The ends never meet.
    pub fn grip(&mut self, last: bool, drawn: usize) {
        let at = self.meant(drawn);
        let Some((from, to)) = self.marked() else { return };
        (self.mark, self.cursor) = match last {
            true if at > from => (Some(from), at),
            false if at < to => (Some(at), to),
            _ => return,
        };
    }

    /// Cut, copy, paste, or mark all of it.
    pub fn edit(&mut self, e: Edit, clip: &mut String) -> Option<Out> {
        let words = self.marked().and_then(|(a, b)| self.field.text.get(a..b)).filter(|_| !self.field.secret);
        match e {
            Edit::All => {
                (self.mark, self.cursor) = (Some(0), self.field.text.len());
                None
            }
            Edit::Copy => {
                *clip = words?.to_string();
                // (The row stays: the next thing is to paste it.)
                self.mark = None;
                None
            }
            Edit::Cut => {
                *clip = words?.to_string();
                self.put("");
                self.told(false)
            }
            Edit::Paste if self.id.is_none() => Some(Out::Key { kind: 0, text: clip.clone() }),
            Edit::Paste => {
                self.put(clip);
                self.menu = false;
                self.told(false)
            }
        }
    }

    /// The app gave the field another text of its own: the cursor stays where it was, or goes to the end with it.
    pub fn given(&mut self, f: &Field) {
        if f.text != self.field.text {
            let end = self.cursor == self.field.text.len();
            self.cursor = if end { f.text.len() } else { whole(&f.text, self.cursor) };
            self.mark = None;
        }
        self.field = f.clone();
        self.capital();
    }

    /// A finger drags the keyboard down; true when it goes away.
    pub fn drag(&mut self, d: Drag) -> bool {
        self.down = if d.phase == Phase::End { 0.0 } else { d.dy.max(0.0) };
        d.phase == Phase::End && (d.dy > AWAY.0 || d.dy > 0.0 && d.vy > AWAY.1)
    }

    /// The keyboard's sheet, at the foot of the screen, over the home bar `bar`.
    pub fn sheet(&self, st: &style::Style, fonts: (&FontRef, &FontRef), clip: bool, bar: View<Msg>) -> View<Msg> {
        use style::{Elevation, Radius, Role, TextRole};
        let grip = column(vec![row(vec![]).size(36.0, 4.0).fill(st.color(Role::Outline), 2.0, 0.0)])
            .cross(Cross::Center)
            .main(Main::Center)
            .height(Size::Fixed(18.0))
            .key(SHEET + 1)
            .on_tap(Msg::KeysAway);
        let mut parts = vec![grip];
        if self.menu {
            let some = self.marked().is_some() && !self.field.secret;
            let one = |label: &str, yes: bool, e: Edit| {
                column(vec![
                    text(label.to_string(), fonts.1, st.text(TextRole::Body).size).color(st.color(Role::OnSurface)),
                ])
                .cross(Cross::Center)
                .main(Main::Center)
                .grow(1.0)
                .height(Size::Fixed(style::TOUCH_MIN))
                .fill(st.color(Role::Veil), st.radius(Radius::M), 0.0)
                .opacity(if yes { 1.0 } else { style::DISABLED })
                .disabled(!yes)
                .on_tap(Msg::Edit(e))
            };
            let row = row(vec![
                one("Cut", some, Edit::Cut),
                one("Copy", some, Edit::Copy),
                one("Paste", clip, Edit::Paste),
                one("All", !self.field.text.is_empty(), Edit::All),
            ]);
            parts.push(row.spacing(6.0).padding_each(5.0, 0.0, 5.0, 4.0).key(SHEET + 2));
        }
        let lit = !self.field.many && !self.field.text.is_empty();
        let enter = word(self.field.enter, self.field.many);
        parts.push(self.keyboard.view(st, fonts.0, fonts.1, enter, lit, Msg::TypeKey).key(SHEET + 3));
        parts.push(bar);
        column(parts)
            .cross(Cross::Stretch)
            // Opaque: what is under it is not composed.
            .fill(st.color(Role::SurfaceRaised), st.radius(Radius::Xl), st.elevation(Elevation::High))
            .solid()
            // (Beside the keys is nobody's: the page behind would put the keyboard away.)
            .on_tap(Msg::Ignore)
            .key(SHEET)
            .on_drag(Msg::KeysDrag)
            .offset(0.0, self.down)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(text: &str) -> Typing {
        Typing::new(0, Some(7), Field { text: text.into(), limit: MAX_FIELD, many: true, ..Default::default() })
    }

    #[test]
    fn letters_go_where_the_cursor_is_and_back_takes_whole_ones() {
        let mut t = on("héllo");
        t.finger(3, Press::Tap);
        t.press(Key::Char('x'));
        assert_eq!((t.field.text.as_str(), t.cursor), ("héxllo", 4));
        t.press(Key::Back);
        let (out, away) = t.press(Key::Back);
        assert_eq!((t.field.text.as_str(), t.cursor, away), ("hllo", 1, false));
        assert_eq!(out, Some(Out::Typed { id: 7, text: "hllo".into(), seq: 3, enter: false }));
        t.finger(0, Press::Tap);
        assert_eq!(t.press(Key::Back), (None, false), "nothing before it");
        // A place inside a character is the one before it, one past the end the end.
        let mut t = on("é");
        t.finger(1, Press::Tap);
        assert_eq!(t.cursor, 0);
        t.finger(99, Press::Tap);
        assert_eq!(t.cursor, 2);
    }

    #[test]
    fn sentences_begin_with_a_capital_and_enter_means_what_the_app_says() {
        let mut t = on("");
        for k in "hi. yo".chars().map(|c| if c == ' ' { Key::Space } else { Key::Char(c) }) {
            t.press(k);
        }
        t.press(Key::Enter);
        t.press(Key::Char('a'));
        assert_eq!(t.field.text, "Hi. Yo\nA");
        t.field.many = false;
        for (enter, away) in [(0, true), (1, false), (2, true), (3, false), (4, true), (5, false), (99, true)] {
            t.field.enter = enter;
            let (out, went) = t.press(Key::Enter);
            assert!(matches!(out, Some(Out::Typed { enter: true, .. })) && went == away);
        }
        let mut t = Typing::new(0, Some(1), Field { enter: 4, limit: 9, ..Default::default() });
        t.press(Key::Char('w'));
        assert_eq!(t.field.text, "w", "an address has no sentences");
    }

    #[test]
    fn words_are_marked_dragged_cut_and_pasted_and_the_limit_holds() {
        let (mut t, mut clip) = (on("one two, three"), String::new());
        t.finger(5, Press::Long);
        assert_eq!((t.marked(), t.menu), (Some((4, 7)), true));
        t.grip(true, 99);
        t.grip(false, 14);
        assert_eq!(t.marked(), Some((4, 14)), "the ends do not meet");
        t.grip(true, 8);
        assert!(t.edit(Edit::Cut, &mut clip).is_some());
        assert_eq!((t.field.text.as_str(), clip.as_str()), ("one  three", "two,"));
        t.field.limit = 12;
        t.edit(Edit::Paste, &mut clip);
        assert_eq!((t.field.text.as_str(), t.cursor), ("one tw three", 6));
        t.press(Key::Char('x'));
        assert_eq!(t.field.text.len(), 12);
        t.edit(Edit::All, &mut clip);
        t.press(Key::Char('z'));
        assert_eq!(t.field.text, "z");
        // One line takes no line ends, nothing takes control characters.
        t.field.many = false;
        clip = "a\nb\0c\u{1b}".into();
        t.edit(Edit::Paste, &mut clip);
        assert_eq!(t.field.text, "zabc");
        assert_eq!(on("").edit(Edit::Copy, &mut clip), None);
    }

    #[test]
    fn a_secret_is_dots_and_does_not_leave() {
        let mut t = on("pässword");
        t.field.secret = true;
        assert_eq!(Typing::shown(&t.field), "••••••••");
        t.finger(6, Press::Tap);
        assert_eq!((t.cursor, t.drawn(t.cursor)), (3, 6));
        let mut clip = String::new();
        t.finger(6, Press::Long);
        assert_eq!(t.marked(), Some((0, 9)));
        t.edit(Edit::Copy, &mut clip);
        t.edit(Edit::Cut, &mut clip);
        assert_eq!((clip.as_str(), t.field.text.as_str()), ("", "pässword"));
    }

    #[test]
    fn an_app_that_draws_its_own_text_gets_keys() {
        let mut t = Typing::new(0, None, Field::default());
        t.press(Key::Shift);
        assert_eq!(t.press(Key::Char('a')).0, Some(Out::Key { kind: 0, text: "A".into() }));
        assert_eq!(t.press(Key::Space).0, Some(Out::Key { kind: 0, text: " ".into() }));
        assert_eq!(t.press(Key::Back).0, Some(Out::Key { kind: 1, text: String::new() }));
        assert_eq!(t.press(Key::Enter), (Some(Out::Key { kind: 2, text: String::new() }), false));
    }

    #[test]
    fn a_text_the_app_gives_keeps_the_cursor_in_it() {
        let mut t = on("abcdef");
        t.given(&Field { text: String::new(), ..t.field.clone() });
        assert_eq!(t.cursor, 0);
        let mut t = on("abcdef");
        t.finger(5, Press::Tap);
        t.given(&Field { text: "aééb".into(), ..t.field.clone() });
        assert_eq!((t.cursor, t.mark), (5, None));
    }

    #[test]
    fn an_app_is_told_a_field_once_however_many_keys_changed_it() {
        let typed = |id, seq: u32, enter| Out::Typed { id, text: seq.to_string(), seq, enter };
        let key = Out::Key { kind: 1, text: String::new() };
        let out = vec![typed(1, 1, false), typed(1, 2, true), typed(1, 3, false), typed(2, 1, false), key];
        let told: Vec<u16> = said(out, &mut crate::remote::Tree::default()).iter().map(|m| m.id()).collect();
        assert_eq!(told, [75, 75, 75, 76]);
    }
}
