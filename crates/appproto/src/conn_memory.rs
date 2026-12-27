//! [`Conn`] where there are no sockets: the page that shows Lumen in a browser (the page's own project), where the shell and its
//! apps are one program on one thread. The same messages, encoded and read the same way, in two queues.

use crate::Message;
use crate::msgs::Msg;
use crate::wire::{self, Error, Fds};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;

/// What a non-blocking read found.
#[derive(Debug)]
pub enum Got<M = Msg> {
    Msg(M),
    Bad(Error),
    Closed,
    Nothing,
}

/// Packets on their way in one direction.
type Queue = Rc<RefCell<VecDeque<Vec<u8>>>>;

/// The most packets one side may leave unread: a side that does not read is told `WouldBlock`, as by a full socket.
const MOST: usize = 4096;

/// One end. The other end is gone when nobody else holds its queues.
#[derive(Debug)]
pub struct Conn {
    out: Queue,
    into: Queue,
}

impl Conn {
    pub fn pair() -> io::Result<(Conn, Conn)> {
        let (a, b) = (Queue::default(), Queue::default());
        Ok((Conn { out: a.clone(), into: b.clone() }, Conn { out: b, into: a }))
    }

    pub fn send(&self, m: &impl Message) -> io::Result<()> {
        let w = m.encode().map_err(|e| io::Error::other(e.to_string()))?;
        if Rc::strong_count(&self.out) < 2 {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        // Files and shared pictures are not handed over here.
        if !w.fds.is_empty() {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let mut q = self.out.borrow_mut();
        if q.len() >= MOST {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        q.push_back(w.buf);
        Ok(())
    }

    pub fn send_now(&self, m: &impl Message) -> io::Result<()> {
        self.send(m)
    }

    /// The next message. There is nobody to wait for on one thread: asked to `wait` with none there, it is an error.
    pub fn recv(&self, wait: bool) -> io::Result<Got> {
        let packet = self.into.borrow_mut().pop_front();
        let Some(packet) = packet else {
            return match (Rc::strong_count(&self.into) < 2, wait) {
                (true, _) => Ok(Got::Closed),
                (false, true) => Err(io::Error::from(io::ErrorKind::WouldBlock)),
                (false, false) => Ok(Got::Nothing),
            };
        };
        Ok(match wire::frame(&packet).and_then(|(id, body)| Msg::decode(id, body, Fds(vec![]))) {
            Ok(m) => Got::Msg(m),
            Err(e) => Got::Bad(e),
        })
    }
}
