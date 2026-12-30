//! Writing a Lumen app in Rust (D49 (4)): a safe layer over the C ABI every SDK shares (`lumenc`,
//! sdk/include/lumen/lumen.h). Connect, build the UI as a tree of nodes, commit, then answer events. The system keeps
//! the tree, lays it out, animates every change and turns touches into [`Event`]s, so an app only says what changed
//! (D49 (3)); a slow app never makes the screen stutter.
//!
//! Most apps are written with [`kit`]: a state and a function that says what the screen is for it. Under it are the
//! calls below, for an app that wants to edit the tree itself:
//!
//! ```no_run
//! let mut app = lumenapp::App::connect("hello")?;
//! let col = app.column(lumenapp::ROOT)?;
//! let label = app.text(col, "Count: 0", 34.0)?;
//! app.button(col, "Add one", 1)?;
//! app.commit()?;
//! let mut n = 0;
//! while let lumenapp::Event::Tapped(1) = app.wait()? {
//!     n += 1;
//!     app.set_text(label, &format!("Count: {n}"), 34.0)?;
//!     app.commit()?;
//! }
//! # Ok::<(), std::io::Error>(())
//! ```

use std::io;

pub mod kit;

pub use lumenc::{Fold, Layout};

/// The system style's tokens (D110): an app names them, the system gives the values of the user's style and
/// restyles the app when the user changes it.
pub use style::{Elevation, Motion, Radius, Role, Space, TextRole};

/// The app's own data folder (D64; installed apps only): kept across restarts and reboots, removed at uninstall.
/// `data::read(name, max)`, `data::write(name, bytes)` and `data::remove(name)`: plain names, whole files (old or new after a crash).
pub use lumenc::{data, secret::is_sealed};

/// A node of the app's tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node(pub u32);

/// Where a label's lines sit across its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start = 0,
    Center = 1,
    End = 2,
}

/// The app's root: everything else hangs under it.
pub const ROOT: Node = Node(0);

#[derive(Debug)]
pub enum Event {
    /// A node with this tap tag was tapped.
    Tapped(u32),
    /// The window was closed: end.
    Close,
    /// An ask was answered with this file (open for reading) and its name.
    Granted { ask: u32, file: std::fs::File, name: String },
    /// The owner gave the PIN for this ask: [`App::seal`] and [`App::open`] work until [`App::forget`].
    Secret(u32),
    /// An ask was turned down.
    Denied(u32),
    /// A surface's buffers arrived: [`App::frame`] gives one to draw into.
    Surface(Node),
    /// The surface's last frame is on screen: draw the next (once per screen frame).
    Frame(Node),
    /// The app is out of sight: save now. A few seconds later it is frozen (no code of it runs), and it may be ended
    /// there without another word; it then starts again from what it saved (D139).
    Hidden,
    /// The app is in sight again, as it left off.
    Shown,
    /// The time [`App::tick`] asked for has passed.
    Tick,
    /// The owner said whether the app's alarms ring.
    Alarms(bool),
    /// The owner's clock changed zone: [`App::zone`] has the new one.
    Zone,
    /// The text of this field ([`App::field`]) is this now; and Enter was tapped.
    Typed { field: Node, text: String, enter: bool },
    /// A key of the keyboard [`App::keys`] asked for.
    Key(Key),
}

/// A key, for an app that draws its own text.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    /// This was typed or pasted.
    Text(String),
    /// The letter before the cursor goes.
    Back,
    Enter,
    /// The owner put the keyboard away.
    Away,
}

/// The word on the keyboard's Enter key.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Enter {
    #[default]
    Done = 0,
    Next = 1,
    Search = 2,
    Send = 3,
    Go = 4,
    Add = 5,
}

/// A text field ([`App::field`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub text: String,
    /// Shown faint while there is no text.
    pub hint: String,
    /// More lines than one: Enter begins a new one.
    pub many: bool,
    pub enter: Enter,
    /// Most bytes of text (0: 16384, the most there is).
    pub limit: u32,
    /// Going from false to true opens the keyboard on it, back to false puts it away.
    pub focus: bool,
    /// Drawn as dots, and not to be copied.
    pub secret: bool,
    /// The keyboard opens on its numbers.
    pub digits: bool,
}

/// A buffer of a surface to draw one frame into: RGBA8 premultiplied, rows top first, `width * 4` bytes each.
pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    /// Bytes from one row to the next in `pixels` (at least `width * 4`; the rest of a row is not shown).
    pub stride: u32,
    pub pixels: &'a mut [u8],
}

pub const WHITE: u32 = 0xffff_ffff;

/// What a home card counts, by the system's clock (times in seconds since 1970).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Count {
    #[default]
    None,
    /// The time left until then.
    Down(u64),
    /// The time gone since then.
    Up(u64),
}

/// When an alarm rings, see [`App::alarm`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    /// Once, seconds since 1970.
    At(u64),
    /// At this minute of the owner's day, on these weekdays (bit 0 Monday to bit 6 Sunday).
    Days { minute: u16, days: u8 },
}

/// Cities with their time zones, and a search in them, for an app that shows or asks for one.
pub use place;

/// A card on the home (D140), see [`App::card`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Card<'a> {
    /// At most 48 characters are shown, of `text` at most 96.
    pub title: &'a str,
    pub text: &'a str,
    /// When it goes by itself (seconds since 1970; at most a day ahead).
    pub until: u64,
    pub count: Count,
    /// Percent done, shown as a bar.
    pub progress: Option<u8>,
}

/// The app's connection to the system.
pub struct App(*mut lumenc::LumenApp);

fn ok(r: i32) -> io::Result<()> {
    if r == 0 { Ok(()) } else { Err(io::Error::other("the connection to the system failed")) }
}

impl Drop for App {
    fn drop(&mut self) {
        // SAFETY: from lumen_connect, freed only here.
        unsafe { lumenc::lumen_free(self.0) }
    }
}

impl App {
    /// The connection the system handed this app, introduced by `name`.
    pub fn connect(name: &str) -> io::Result<App> {
        // SAFETY: a live string of that length.
        let a = unsafe { lumenc::lumen_connect(name.as_ptr(), name.len()) };
        if a.is_null() {
            return Err(io::Error::other("no connection: apps are started by the system"));
        }
        Ok(App(a))
    }

    /// The app's room, in units.
    pub fn size(&self) -> (f32, f32) {
        (lumenc::lumen_width(self.0), lumenc::lumen_height(self.0))
    }

    /// A new node at the end of `parent`'s children.
    pub fn node(&mut self, parent: Node) -> io::Result<Node> {
        match lumenc::lumen_node(self.0, parent.0) {
            0 => Err(io::Error::other("no node")),
            id => Ok(Node(id)),
        }
    }

    /// A new node at child position `index` of `parent` (past the end: last).
    pub fn node_at(&mut self, parent: Node, index: u32) -> io::Result<Node> {
        match lumenc::lumen_node_at(self.0, parent.0, index) {
            0 => Err(io::Error::other("no node")),
            id => Ok(Node(id)),
        }
    }

    /// To child position `index` among its siblings, counted without it: the system moves it there.
    pub fn move_to(&mut self, n: Node, index: u32) -> io::Result<()> {
        ok(lumenc::lumen_move(self.0, n.0, index))
    }

    /// The node is the app's thing `thing` (0: none): see `lumen_set_morph`.
    pub fn morph(&mut self, n: Node, thing: u64) -> io::Result<()> {
        ok(lumenc::lumen_set_morph(self.0, n.0, thing))
    }

    /// Comes and goes where it is, with what it holds: see `lumen_set_apart`.
    pub fn apart(&mut self, n: Node, on: bool) -> io::Result<()> {
        ok(lumenc::lumen_set_apart(self.0, n.0, on))
    }

    /// Tags for a long press and for a node pulled down (0: neither): see `lumen_set_reach`.
    pub fn reach(&mut self, n: Node, held: u32, pulled: u32) -> io::Result<()> {
        ok(lumenc::lumen_set_reach(self.0, n.0, held, pulled))
    }

    /// Placed where the thing `thing` is on the screen (0: not): see `lumen_set_near`.
    pub fn near(&mut self, n: Node, thing: u64) -> io::Result<()> {
        ok(lumenc::lumen_set_near(self.0, n.0, thing))
    }

    /// Follows the scrolling node beside it: see [`Fold`].
    pub fn fold(&mut self, n: Node, f: Option<Fold>) -> io::Result<()> {
        // SAFETY: a live Fold, or NULL.
        ok(unsafe { lumenc::lumen_set_fold(self.0, n.0, f.as_ref().map_or(std::ptr::null(), |f| f)) })
    }

    /// The page's own title, in place of the window's.
    pub fn title(&mut self, n: Node, on: bool) -> io::Result<()> {
        ok(lumenc::lumen_set_title(self.0, n.0, on))
    }

    pub fn remove(&mut self, n: Node) -> io::Result<()> {
        ok(lumenc::lumen_remove(self.0, n.0))
    }

    pub fn layout(&mut self, n: Node, l: Layout) -> io::Result<()> {
        // SAFETY: a live Layout.
        ok(unsafe { lumenc::lumen_set_layout(self.0, n.0, &l) })
    }

    pub fn fill(&mut self, n: Node, color: u32, radius: f32, elevation: f32) -> io::Result<()> {
        ok(lumenc::lumen_set_fill(self.0, n.0, color, radius, elevation))
    }

    pub fn label(&mut self, n: Node, text: &str, size: f32, color: u32, semibold: bool) -> io::Result<()> {
        self.label_aligned(n, text, size, color, semibold, Align::Start)
    }

    /// A label whose lines sit at the start, centre or end of the node's width.
    pub fn label_aligned(
        &mut self,
        n: Node,
        text: &str,
        size: f32,
        color: u32,
        semibold: bool,
        align: Align,
    ) -> io::Result<()> {
        // SAFETY: a live string of that length.
        ok(unsafe {
            lumenc::lumen_set_label(
                self.0,
                n.0,
                text.as_ptr(),
                text.len(),
                size,
                color,
                align as u8,
                u8::from(semibold),
            )
        })
    }

    /// A card in the system style: it follows the user's theme (dark or light, accent, contrast, roundness).
    pub fn fill_style(&mut self, n: Node, role: Role, radius: Radius, elevation: Elevation) -> io::Result<()> {
        ok(lumenc::lumen_set_fill_style(self.0, n.0, role as u8, radius as u8, elevation as u8))
    }

    /// Text in a text style and a colour role of the system style: it follows the user's theme and text size.
    pub fn label_style(&mut self, n: Node, text: &str, style: TextRole, role: Role, align: Align) -> io::Result<()> {
        // SAFETY: a live string of that length.
        ok(unsafe {
            lumenc::lumen_set_label_style(self.0, n.0, text.as_ptr(), text.len(), style as u8, role as u8, align as u8)
        })
    }

    /// Opacity and scale, with the spring that moves changes of this node and its children.
    pub fn look_spring(&mut self, n: Node, opacity: f32, scale: f32, spring: Motion) -> io::Result<()> {
        ok(lumenc::lumen_set_look_spring(self.0, n.0, opacity, scale, spring as u8))
    }

    /// Disabled (dimmed, no taps reach it or its children) and selected (the accent's soft card): the system
    /// draws both, the same in every app.
    pub fn state(&mut self, n: Node, disabled: bool, selected: bool) -> io::Result<()> {
        ok(lumenc::lumen_set_state(self.0, n.0, disabled, selected))
    }

    /// The app's card on the home (one per app; a later one replaces it), or none. The system draws it under the
    /// app's name and icon and counts its time; it stays when the app ends, until its end or until the owner
    /// removes it.
    pub fn card(&mut self, c: Option<&Card>) -> io::Result<()> {
        let c = c.map(|c| {
            let (count, at) = match c.count {
                Count::None => (0, 0),
                Count::Down(at) => (1, at),
                Count::Up(at) => (2, at),
            };
            let progress = c.progress.map_or(0, |p| p.min(100) + 1);
            let (title, title_len, text, text_len) = (c.title.as_ptr(), c.title.len(), c.text.as_ptr(), c.text.len());
            lumenc::Card { title, title_len, text, text_len, until: c.until, at, count, progress }
        });
        // SAFETY: the card and its strings are live for the call.
        ok(unsafe { lumenc::lumen_set_card(self.0, c.as_ref().map_or(std::ptr::null(), |c| c)) })
    }

    /// The system rings for the app at `when` (None: no more), under the app's name and icon and with `title`, whether
    /// the app runs or not (D153). `id` is the app's own number, at most 32 of them. The first one asks the owner:
    /// [`Event::Alarms`] tells the answer.
    pub fn alarm(&mut self, id: u32, title: &str, when: Option<When>) -> io::Result<()> {
        self.set_alarm(id, title, when, false)
    }

    /// A reminder: as [`App::alarm`], but felt once and not repeated when nobody answers.
    pub fn remind(&mut self, id: u32, title: &str, when: Option<When>) -> io::Result<()> {
        self.set_alarm(id, title, when, true)
    }

    fn set_alarm(&mut self, id: u32, title: &str, when: Option<When>, quiet: bool) -> io::Result<()> {
        let (at, minute, days) = match when {
            None => (0, 0, 0),
            Some(When::At(t)) => (t, 0, 0),
            Some(When::Days { minute, days }) => (0, minute, days),
        };
        // SAFETY: the title is live for the call.
        ok(unsafe { lumenc::lumen_set_alarm(self.0, id, title.as_ptr(), title.len(), at, minute, days, quiet) })
    }

    /// Seconds the owner's clock is ahead of UTC now.
    pub fn zone(&self) -> i32 {
        lumenc::lumen_zone(self.0)
    }

    /// An [`Event::Tick`] every `ms` milliseconds while the app is in sight, as the clock passes a multiple of them (1000:
    /// as the second changes). 0: none.
    pub fn tick(&mut self, ms: u32) -> io::Result<()> {
        ok(lumenc::lumen_set_tick(self.0, ms))
    }

    pub fn on_tap(&mut self, n: Node, tag: u32) -> io::Result<()> {
        ok(lumenc::lumen_set_tap(self.0, n.0, tag))
    }

    pub fn look(&mut self, n: Node, opacity: f32, scale: f32) -> io::Result<()> {
        ok(lumenc::lumen_set_look(self.0, n.0, opacity, scale))
    }

    /// Shows everything sent since the last commit, at once.
    pub fn commit(&mut self) -> io::Result<()> {
        ok(lumenc::lumen_commit(self.0))
    }

    /// Waits for the next event.
    pub fn wait(&mut self) -> io::Result<Event> {
        let mut e = lumenc::Event::default();
        // SAFETY: a live, writable event.
        ok(unsafe { lumenc::lumen_wait(self.0, &mut e) })?;
        Ok(match e.kind {
            lumenc::EVENT_TAPPED => Event::Tapped(e.tag),
            lumenc::EVENT_GRANTED if e.fd >= 0 => {
                // SAFETY: lumen_wait hands over a descriptor the kernel installed for us, owned by nobody else.
                let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(e.fd) };
                let mut buf = vec![0u8; 256];
                // SAFETY: a live buffer of buf.len() bytes.
                let n = unsafe { lumenc::lumen_granted_name(self.0, buf.as_mut_ptr(), buf.len()) };
                buf.truncate(usize::try_from(n).unwrap_or(0));
                Event::Granted { ask: e.tag, file, name: String::from_utf8_lossy(&buf).into_owned() }
            }
            lumenc::EVENT_SECRET => Event::Secret(e.tag),
            lumenc::EVENT_GRANTED | lumenc::EVENT_DENIED => Event::Denied(e.tag),
            lumenc::EVENT_SURFACE => Event::Surface(Node(e.tag)),
            lumenc::EVENT_FRAME => Event::Frame(Node(e.tag)),
            lumenc::EVENT_HIDDEN => Event::Hidden,
            lumenc::EVENT_SHOWN => Event::Shown,
            lumenc::EVENT_TICK => Event::Tick,
            lumenc::EVENT_ALARMS => Event::Alarms(e.tag == 1),
            lumenc::EVENT_ZONE => Event::Zone,
            k @ (lumenc::EVENT_TYPED | lumenc::EVENT_ENTERED) => {
                Event::Typed { field: Node(e.tag), text: self.typed(), enter: k == lumenc::EVENT_ENTERED }
            }
            lumenc::EVENT_KEY => Event::Key(match e.tag {
                lumenc::KEY_BACK => Key::Back,
                lumenc::KEY_ENTER => Key::Enter,
                lumenc::KEY_AWAY => Key::Away,
                _ => Key::Text(self.typed()),
            }),
            _ => Event::Close,
        })
    }

    fn typed(&self) -> String {
        let mut buf = vec![0u8; 16 << 10];
        // SAFETY: `buf` is writable for its length.
        let n = unsafe { lumenc::lumen_typed(self.0, buf.as_mut_ptr(), buf.len()) };
        buf.truncate(usize::try_from(n).unwrap_or(0));
        String::from_utf8_lossy(&buf).into_owned()
    }

    /// Makes the node a text field: the system draws its text, cursor and keyboard, and [`Event::Typed`] says what the text
    /// became. It looks as the node's label (whose words are not shown), fill and layout say. Send it again only to change
    /// it yourself.
    pub fn field(&mut self, n: Node, f: &Field) -> io::Result<()> {
        let f = lumenc::Field {
            text: f.text.as_ptr(),
            text_len: f.text.len(),
            hint: f.hint.as_ptr(),
            hint_len: f.hint.len(),
            limit: f.limit,
            many: f.many.into(),
            enter: f.enter as u8,
            focus: f.focus.into(),
            secret: f.secret.into(),
            digits: f.digits.into(),
        };
        // SAFETY: the strings are live for the call.
        ok(unsafe { lumenc::lumen_set_field(self.0, n.0, &f) })
    }

    /// The keyboard for an app that draws its own text: each key is an [`Event::Key`]. None: it goes.
    pub fn keys(&mut self, enter: Option<Enter>) -> io::Result<()> {
        ok(lumenc::lumen_keys(self.0, enter.is_some(), enter.unwrap_or_default() as u8))
    }

    /// Asks the user for a file (D64: they pick it, and only it is handed over); `why` is shown above the picker.
    /// The answer is a later [`Event::Granted`] or [`Event::Denied`] with this `ask`.
    pub fn ask_file(&mut self, ask: u32, why: &str) -> io::Result<()> {
        // SAFETY: `why` is live for the call.
        ok(unsafe { lumenc::lumen_ask(self.0, ask, lumenc::ASK_FILE, why.as_ptr(), why.len()) })
    }

    /// Asks the owner for the PIN (D155), to seal or open this app's secrets; `why` is shown above the system's pad, and the
    /// app never sees the PIN. The answer is a later [`Event::Secret`] or [`Event::Denied`] with this `ask`.
    pub fn ask_secret(&mut self, ask: u32, why: &str) -> io::Result<()> {
        // SAFETY: `why` is live for the call.
        ok(unsafe { lumenc::lumen_ask(self.0, ask, lumenc::ASK_SECRET, why.as_ptr(), why.len()) })
    }

    /// `plain` sealed, to keep in a file: only this app opens it, only after the owner's PIN, only under the same `name`.
    /// None without the PIN ([`App::ask_secret`]). With the PIN lost it is lost too: say so before the first.
    pub fn seal(&mut self, name: &str, plain: &[u8]) -> Option<Vec<u8>> {
        let mut out = vec![0u8; plain.len().checked_add(lumenc::secret::MORE)?];
        let (n, p, o) = (name.as_ptr(), plain.as_ptr(), out.as_mut_ptr());
        // SAFETY: all three are live for the call, with their own lengths.
        let len = unsafe { lumenc::lumen_seal(self.0, n, name.len(), p, plain.len(), o, out.len()) };
        out.truncate(usize::try_from(len).ok()?);
        Some(out)
    }

    /// What [`App::seal`] sealed under `name`. None without the PIN, or when it is not that.
    pub fn open(&mut self, name: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        let mut out = vec![0u8; sealed.len()];
        let (n, p, o) = (name.as_ptr(), sealed.as_ptr(), out.as_mut_ptr());
        // SAFETY: all three are live for the call, with their own lengths.
        let len = unsafe { lumenc::lumen_open(self.0, n, name.len(), p, sealed.len(), o, out.len()) };
        out.truncate(usize::try_from(len).ok()?);
        Some(out)
    }

    /// Locks this app's secrets again: call it when what was opened is closed. (Out of sight they lock by themselves, once
    /// [`Event::Hidden`] was handled.)
    pub fn forget(&mut self) {
        lumenc::lumen_forget(self.0);
    }

    /// Pixels per unit on this screen.
    pub fn unit(&self) -> f32 {
        lumenc::lumen_unit(self.0)
    }

    /// Makes `n` show pixels the app draws itself (D65), `width` x `height`; its box becomes that size. The buffers
    /// come as [`Event::Surface`].
    pub fn surface(&mut self, n: Node, width: u32, height: u32) -> io::Result<()> {
        ok(lumenc::lumen_surface(self.0, n.0, width, height))
    }

    /// A buffer to draw `n`'s next frame into, or None while the system holds both (wait for [`Event::Frame`]).
    pub fn frame(&mut self, n: Node) -> Option<Frame<'_>> {
        let (mut width, mut height, mut stride) = (0, 0, 0);
        // SAFETY: live, writable sizes.
        let p = unsafe { lumenc::lumen_frame(self.0, n.0, &mut width, &mut height, &mut stride) };
        if p.is_null() {
            return None;
        }
        // SAFETY: lumen_frame hands out a mapping of stride * height bytes (checked when it was mapped), the app's
        // alone until present; the borrow of self keeps it from being handed out twice.
        let pixels = unsafe { std::slice::from_raw_parts_mut(p, stride as usize * height as usize) };
        Some(Frame { width, height, stride, pixels })
    }

    /// Shows the frame drawn into [`App::frame`]'s buffer from the next screen frame on.
    pub fn present(&mut self, n: Node) -> io::Result<()> {
        ok(lumenc::lumen_present(self.0, n.0))
    }

    // ---- small helpers over the nodes ----

    /// A column under `parent` that fills it.
    pub fn column(&mut self, parent: Node) -> io::Result<Node> {
        let n = self.node(parent)?;
        self.layout(
            n,
            Layout { cross: 3, width_kind: 2, width: 1.0, height_kind: 2, height: 1.0, ..Default::default() },
        )?;
        Ok(n)
    }

    /// A row under `parent` as wide as it, its children side by side `spacing` apart.
    pub fn row(&mut self, parent: Node, spacing: f32) -> io::Result<Node> {
        let n = self.node(parent)?;
        self.layout(n, Layout { axis: 1, cross: 3, width_kind: 2, width: 1.0, spacing, ..Default::default() })?;
        Ok(n)
    }

    /// A line of text at a size of the app's own choosing (units), in the system's text colour.
    pub fn text(&mut self, parent: Node, text: &str, size: f32) -> io::Result<Node> {
        let n = self.node(parent)?;
        self.set_text(n, text, size)?;
        Ok(n)
    }

    pub fn set_text(&mut self, n: Node, text: &str, size: f32) -> io::Result<()> {
        self.sized(n, text, size, Role::OnSurface)
    }

    /// Raw values and tokens mixed (D88): `style` and `role` are token numbers or [`lumenc::RAW`].
    #[allow(clippy::too_many_arguments)]
    fn label_mixed(
        &mut self,
        n: Node,
        text: &str,
        size: f32,
        color: u32,
        align: Align,
        bold: bool,
        style: u8,
        role: u8,
    ) -> io::Result<()> {
        let (s, len, align, bold) = (text.as_ptr(), text.len(), align as u8, u8::from(bold));
        // SAFETY: a live string of that length.
        ok(unsafe { lumenc::lumen_set_label_mixed(self.0, n.0, s, len, size, color, align, bold, style, role) })
    }

    /// Raw values and tokens mixed (D88): the last three are token numbers or [`lumenc::RAW`].
    #[allow(clippy::too_many_arguments)]
    fn fill_mixed(
        &mut self,
        n: Node,
        color: u32,
        radius: f32,
        elevation: f32,
        role: u8,
        round: u8,
        lift: u8,
    ) -> io::Result<()> {
        ok(lumenc::lumen_set_fill_mixed(self.0, n.0, color, radius, elevation, role, round, lift))
    }

    /// Text at a raw size in a colour role (the size is the app's, the colour follows the style).
    fn sized(&mut self, n: Node, text: &str, size: f32, role: Role) -> io::Result<()> {
        // The raw colour beside the role is what a system without the role would draw: white, as before.
        self.label_mixed(n, text, size, WHITE, Align::Start, false, lumenc::RAW, role as u8)
    }

    /// A line of text in a text style of the system (it follows the user's text size), in the text colour.
    pub fn styled(&mut self, parent: Node, text: &str, style: TextRole) -> io::Result<Node> {
        let n = self.node(parent)?;
        self.label_style(n, text, style, Role::OnSurface, Align::Start)?;
        Ok(n)
    }

    /// A button in the system style that sends `tag` when tapped (56 units tall: above the 48-unit touch
    /// minimum): a quiet pane with the label on it.
    pub fn button(&mut self, parent: Node, text: &str, tag: u32) -> io::Result<Node> {
        let b = self.node(parent)?;
        self.layout(b, Layout { cross: 1, main: 1, height_kind: 1, height: 56.0, ..Default::default() })?;
        self.fill_style(b, Role::Surface, Radius::L, Elevation::Low)?;
        self.on_tap(b, tag)?;
        let l = self.node(b)?;
        self.label_style(l, text, TextRole::Subheading, Role::OnSurface, Align::Center)?;
        Ok(b)
    }

    /// The main button of a screen: filled with the user's accent.
    pub fn accent_button(&mut self, parent: Node, text: &str, tag: u32) -> io::Result<Node> {
        let b = self.node(parent)?;
        self.layout(b, Layout { cross: 1, main: 1, height_kind: 1, height: 56.0, ..Default::default() })?;
        self.fill_style(b, Role::Accent, Radius::Full, Elevation::None)?;
        self.on_tap(b, tag)?;
        let l = self.node(b)?;
        self.label_style(l, text, TextRole::Subheading, Role::OnAccent, Align::Center)?;
        Ok(b)
    }
}
