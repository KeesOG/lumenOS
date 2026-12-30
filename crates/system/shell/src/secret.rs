//! The owner's PIN asked for an app (D155): the system's pad as a sheet over the app's window, which says who asks and
//! why. The app hears only the key of its own secrets, or no. The digits go to init, which checks and counts them as the
//! lock screen's (D61), so an app is no way round the limit.

use crate::home::{Home, Msg};
use crate::system::{PinFor, PinKey, PinPad};
use style::{Elevation, Radius, Role, TextRole};
use ui::{Align, Cross, Main, Size, View, column, spacer, text};

pub const SECRET_PAD: u64 = 5700;
pub const SECRET_SHEET: u64 = 5750;
pub const SECRET_CANCEL: u64 = 5751;

/// What an ask came to.
#[derive(Debug, PartialEq)]
pub enum Came {
    Waiting,
    No,
    Key(pinproto::AppKey),
}

/// The sheet over the app.
#[derive(Debug)]
pub struct AppPin {
    /// The ask's number, never used again: an answer goes to the ask it was checked for, or nowhere.
    n: u64,
    /// The app's id, for init.
    id: String,
    why: String,
    /// None: the phone has no PIN, so there is nothing to lock with.
    pad: Option<PinPad>,
}

/// What Home keeps of it.
#[derive(Debug, Default)]
pub struct Secrets {
    pub sheet: Option<AppPin>,
    last: u64,
    key: Option<(u64, pinproto::AppKey)>,
}

impl Home {
    /// The app of `tile` asks for its key: the sheet opens. The number is for [`Home::secret_came`].
    pub fn ask_secret(&mut self, tile: usize, why: &str) -> Option<u64> {
        let t = self.tiles.get(tile)?;
        let (id, name) = (t.app()?, t.name.clone());
        self.type_no_more();
        let n = self.secrets.last.wrapping_add(1);
        let has_pin = self.pin_state.as_ref().is_none_or(|s| s.pin);
        let pad = has_pin.then(|| PinPad::new(&format!("Your PIN for {name}")));
        let why = why.chars().filter(|c| !c.is_control()).take(120).collect();
        self.secrets = Secrets { sheet: Some(AppPin { n, id, why, pad }), last: n, key: None };
        Some(n)
    }

    /// What ask `n` came to. A key is given out once.
    pub fn secret_came(&mut self, n: u64) -> Came {
        match self.secrets.key.take_if(|k| k.0 == n) {
            Some((_, k)) => Came::Key(k),
            None if self.secrets.sheet.as_ref().is_some_and(|s| s.n == n) => Came::Waiting,
            None => Came::No,
        }
    }

    /// The sheet goes and a key nobody took with it: the app is out of sight, or the phone is locked.
    pub fn no_secret(&mut self) {
        (self.secrets.sheet, self.secrets.key) = (None, None);
    }

    /// A key of the pad; false: the sheet is not up.
    pub(crate) fn secret_key(&mut self, k: PinKey) -> bool {
        let Some(s) = &mut self.secrets.sheet else { return false };
        let Some(pad) = &mut s.pad else { return true };
        if let Some(pin) = pad.press(k) {
            pad.busy = true;
            pad.note = Some("Checking…".into());
            self.pin_ask = Some((PinFor::Secret(s.n), pinproto::Request::Secret(pin, s.id.clone())));
        }
        true
    }

    /// init's answer for ask `n`.
    pub(crate) fn secret_answer(&mut self, n: u64, r: pinproto::Reply) {
        // Cancelled or gone since: what came is dropped (a key wipes itself).
        let Some(s) = self.secrets.sheet.as_mut().filter(|s| s.n == n) else { return };
        match r {
            pinproto::Reply::Key(k) => {
                self.secrets = Secrets { sheet: None, last: self.secrets.last, key: Some((n, k)) }
            }
            r => {
                if let Some(pad) = &mut s.pad {
                    pad.busy = false;
                    pad.clear();
                    pad.note = Some(crate::system::wrong_line(&r));
                }
            }
        }
    }

    pub(crate) fn secret_sheet(&self, s: &AppPin) -> View<Msg> {
        let st = &self.style;
        let size = |t: TextRole| st.text(t).size;
        let words = |w: String| {
            let t = text(w, &self.regular, size(TextRole::Body)).color(st.color(Role::OnSurfaceDim));
            t.align(Align::Center).width(Size::Grow(1.0))
        };
        let mut parts = vec![];
        if !s.why.is_empty() {
            parts.push(words(s.why.clone()).key(SECRET_SHEET + 2));
        }
        match &s.pad {
            Some(pad) => parts.push(self.pin_pad(pad, SECRET_PAD, false)),
            None => parts.push(words("This phone has no PIN, so there is nothing to lock with.".into())),
        }
        let cancel = text(if s.pad.is_some() { "Cancel" } else { "OK" }, &self.semibold, size(TextRole::BodyLarge));
        parts.push(
            column(vec![cancel.color(st.color(Role::OnSurface))])
                .cross(Cross::Center)
                .main(Main::Center)
                .height(Size::Fixed(56.0))
                .fill(st.color(Role::Veil), st.radius(Radius::M), 0.0)
                .key(SECRET_CANCEL)
                .on_tap(Msg::SecretCancel),
        );
        let sheet = column(parts)
            .spacing(12.0)
            .cross(Cross::Stretch)
            .padding_each(20.0, 22.0, 20.0, 20.0)
            .fill(st.color_at(Role::SurfaceRaised, 0.97), st.radius(Radius::Xl), st.elevation(Elevation::High))
            .on_tap(Msg::Ignore)
            .key(SECRET_SHEET);
        // A tap beside the sheet cancels; none reaches the app's window below.
        column(vec![spacer().grow(1.0), sheet])
            .padding_each(12.0, 0.0, 12.0, 24.0)
            .on_tap(Msg::SecretCancel)
            .key(SECRET_SHEET + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinproto::{AppKey, Reply, Request, State};
    use ui::App;

    fn asked() -> (Home, u64) {
        let mut h = crate::home::tests::home();
        h.pin_state = Some(State { pin: true, ..Default::default() });
        h.tiles = crate::home::tiles(
            &[crate::home::Own { id: "org.a".into(), name: "A".into(), icon: None }],
            &[],
            &[],
            false,
        );
        let tile = h.tiles.iter().position(|t| t.app().as_deref() == Some("org.a")).unwrap();
        let n = h.ask_secret(tile, "To open\nit").unwrap();
        (h, n)
    }

    fn give_pin(h: &mut Home) {
        for d in 1..=4 {
            h.update(Msg::Pin(PinKey::Digit(d)));
        }
        h.update(Msg::Pin(PinKey::Ok));
    }

    #[test]
    fn the_right_pin_gives_the_apps_key_once_and_a_wrong_one_asks_again() {
        let (mut h, n) = asked();
        h.view();
        give_pin(&mut h);
        let ask = h.pin_ask.take();
        assert!(
            matches!(&ask, Some((PinFor::Secret(m), Request::Secret(p, id))) if *m == n && p == b"1234" && id == "org.a")
        );
        h.pin_answer(PinFor::Secret(n), Reply::Wrong { wrong: 1, erase_at: 20, wait: 0 });
        assert_eq!(h.secret_came(n), Came::Waiting);
        give_pin(&mut h);
        h.pin_answer(PinFor::Secret(n), Reply::Key(AppKey([3; 32])));
        assert!(h.secrets.sheet.is_none());
        assert_eq!(h.secret_came(n), Came::Key(AppKey([3; 32])));
        assert_eq!(h.secret_came(n), Came::No);
    }

    #[test]
    fn a_key_never_reaches_another_ask() {
        let (mut h, first) = asked();
        give_pin(&mut h);
        h.update(Msg::SecretCancel);
        assert_eq!(h.secret_came(first), Came::No);
        let tile = h.tiles.iter().position(|t| t.app().is_some()).unwrap();
        let second = h.ask_secret(tile, "").unwrap();
        give_pin(&mut h);
        // The first one's answer comes late.
        h.pin_answer(PinFor::Secret(first), Reply::Key(AppKey([1; 32])));
        assert_eq!((h.secret_came(first), h.secret_came(second)), (Came::No, Came::Waiting));
    }

    #[test]
    fn locking_the_phone_takes_the_sheet_away_and_no_pin_has_no_pad() {
        let (mut h, n) = asked();
        give_pin(&mut h);
        h.lock_now();
        h.pin_answer(PinFor::Secret(n), Reply::Key(AppKey([1; 32])));
        assert_eq!(h.secret_came(n), Came::No);
        let (mut h, _) = asked();
        h.pin_state = Some(State::default());
        let tile = h.tiles.iter().position(|t| t.app().is_some()).unwrap();
        h.ask_secret(tile, "");
        give_pin(&mut h);
        assert!(h.pin_ask.is_none());
        h.view();
    }
}
