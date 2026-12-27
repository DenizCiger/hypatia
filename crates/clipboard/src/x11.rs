//! The clipboard of X11: one connection asks other programs, another one answers them from its own thread.

use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    PropMode, Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent,
    Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

use crate::Contents;

/// What is longer is sent in pieces of this size, as every program does.
const PIECE: usize = 200_000;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        INCR,
        HYPATIA_CLIPBOARD,
        _XKB_RULES_NAMES,
    }
}

/// Rules, model, layouts, variants and options of a keyboard.
pub type Names = [String; 5];

/// A connection with a window nobody sees.
struct Client {
    x: RustConnection,
    root: Window,
    window: Window,
    atoms: Atoms,
}

impl Client {
    fn new(display: Option<&str>) -> Result<Self> {
        let (x, screen) = x11rb::connect(display)?;
        let screen = x.setup().roots.get(screen).ok_or("no screen")?;
        let (root, visual) = (screen.root, screen.root_visual);
        let window = x.generate_id()?;
        x.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        let atoms = Atoms::new(&x)?.reply()?;
        // Where it is missing, only the keyboard's layout stays unknown.
        let _ = x.xkb_use_extension(1, 0).map(|c| c.reply());
        x.flush()?;
        Ok(Self { x, root, window, atoms })
    }

    fn atom(&self, name: &str) -> Result<Atom> {
        Ok(self.x.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }
}

/// What is offered, by atom, and whether nobody has copied anything since.
struct Offer {
    contents: Vec<(Atom, Arc<[u8]>)>,
    current: Arc<AtomicBool>,
}

pub struct Connection {
    asking: Client,
    answering: Arc<Client>,
    offer: Arc<Mutex<Option<Offer>>>,
}

impl Connection {
    pub fn new() -> Result<Self> {
        Self::to(None)
    }

    pub fn to(display: Option<&str>) -> Result<Self> {
        let asking = Client::new(display)?;
        let answering = Arc::new(Client::new(display)?);
        let offer = Arc::new(Mutex::new(None));
        let (client, shared) = (answering.clone(), offer.clone());
        std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || Answers { client: &client, offer: &shared, sending: vec![] }.run())?;
        Ok(Self { asking, answering, offer })
    }

    pub fn offer(&self, contents: Contents) -> Result<Arc<AtomicBool>> {
        let c = &self.answering;
        let atoms = contents.into_iter().map(|(kind, bytes)| Ok((c.atom(&kind)?, bytes)));
        let contents = atoms.collect::<Result<Vec<_>>>()?;
        let current = Arc::new(AtomicBool::new(true));
        let new = Offer { contents, current: current.clone() };
        let old = self.offer.lock().unwrap_or_else(PoisonError::into_inner).replace(new);
        if let Some(old) = old {
            old.current.store(false, Ordering::SeqCst);
        }
        c.x.set_selection_owner(c.window, c.atoms.CLIPBOARD, CURRENT_TIME)?;
        if c.x.get_selection_owner(c.atoms.CLIPBOARD)?.reply()?.owner != c.window {
            return Err("the clipboard belongs to another program".into());
        }
        Ok(current)
    }

    pub fn kinds(&self, wait: Duration) -> Option<Vec<String>> {
        let c = &self.asking;
        let bytes = self.ask(c.atoms.TARGETS, 1 << 16, wait).ok()??;
        let atoms = bytes.as_chunks().0.iter().map(|b| Atom::from_ne_bytes(*b));
        let name = |a| {
            let reply = c.x.get_atom_name(a).ok()?.reply().ok()?;
            String::from_utf8(reply.name).ok()
        };
        Some(atoms.filter_map(name).collect())
    }

    pub fn read(&self, kind: &str, limit: usize, wait: Duration) -> Option<Vec<u8>> {
        self.ask(self.asking.atom(kind).ok()?, limit, wait).ok()?
    }

    /// `None`: not offered in this format, or too long.
    fn ask(&self, target: Atom, limit: usize, wait: Duration) -> Result<Option<Vec<u8>>> {
        let (c, place) = (&self.asking, self.asking.atoms.HYPATIA_CLIPBOARD);
        // What is left of an answer nobody waited for.
        while c.x.poll_for_event()?.is_some() {}
        c.x.delete_property(c.window, place)?;
        c.x.convert_selection(c.window, c.atoms.CLIPBOARD, target, place, CURRENT_TIME)?;
        c.x.flush()?;
        let mut end = Instant::now() + wait;
        let mut pieces: Option<Vec<u8>> = None;
        loop {
            let Some(event) = c.x.poll_for_event()? else {
                if Instant::now() > end {
                    return Err("no answer".into());
                }
                std::thread::sleep(Duration::from_micros(500));
                continue;
            };
            match event {
                Event::SelectionNotify(e) if e.target == target && pieces.is_none() => {
                    if e.property == NONE {
                        return Ok(None);
                    }
                }
                Event::PropertyNotify(e)
                    if e.atom == place && e.state == Property::NEW_VALUE && pieces.is_some() => {}
                _ => continue,
            }
            let any = AtomEnum::ANY;
            // In units of four bytes; no more than what is allowed.
            let most = u32::try_from(limit / 4 + 1)?;
            let got = c.x.get_property(true, c.window, place, any, 0, most)?.reply()?;
            c.x.flush()?;
            end = Instant::now() + wait;
            match &mut pieces {
                _ if got.bytes_after > 0 => return Ok(None),
                None if got.type_ == c.atoms.INCR => pieces = Some(vec![]),
                None => return Ok(Some(got.value).filter(|v| v.len() <= limit)),
                Some(all) if got.value.is_empty() => return Ok(Some(std::mem::take(all))),
                Some(all) if all.len() + got.value.len() > limit => return Ok(None),
                Some(all) => all.extend(got.value),
            }
        }
    }

    /// The names the keyboard was set with, and which of its layouts is switched on.
    pub fn keyboard(&self) -> Option<(Names, u32)> {
        let c = &self.asking;
        let names = c.atoms._XKB_RULES_NAMES;
        let of = c.x.get_property(false, c.root, names, AtomEnum::STRING, 0, 1024).ok()?;
        let of = of.reply().ok()?.value;
        let mut parts = of.split(|b| *b == 0).map(|p| String::from_utf8_lossy(p).into_owned());
        let names: Names = std::array::from_fn(|_| parts.next().unwrap_or_default());
        if names[2].is_empty() {
            return None;
        }
        let state = c.x.xkb_get_state(xkb::ID::USE_CORE_KBD.into()).ok()?.reply().ok()?;
        Some((names, u8::from(state.group).into()))
    }

    pub fn pointer(&self) -> Option<(f32, f32)> {
        let c = &self.asking;
        let ask = |w| c.x.query_pointer(w).ok()?.reply().ok();
        let mut at = ask(c.root)?;
        // Into the window, through the frame a window manager may put around it.
        while at.child != NONE {
            at = ask(at.child)?;
        }
        Some((f32::from(at.win_x), f32::from(at.win_y)))
    }
}

/// Something long on its way to another program.
struct Sending {
    to: Window,
    place: Atom,
    kind: Atom,
    bytes: Arc<[u8]>,
    sent: usize,
}

struct Answers<'a> {
    client: &'a Client,
    offer: &'a Mutex<Option<Offer>>,
    sending: Vec<Sending>,
}

impl Answers<'_> {
    fn run(mut self) {
        while let Ok(event) = self.client.x.wait_for_event() {
            // The other program may be gone: that is no reason to stop.
            let _ = match event {
                Event::SelectionRequest(e) => self.answer(&e),
                Event::PropertyNotify(e) if e.state == Property::DELETE => {
                    self.send_piece(e.window, e.atom)
                }
                Event::SelectionClear(_) => self.lost(),
                _ => Ok(()),
            };
        }
    }

    /// Another program has copied something; unless it was this one, again.
    fn lost(&self) -> Result<()> {
        let c = self.client;
        let mut offer = self.offer.lock().unwrap_or_else(PoisonError::into_inner);
        if c.x.get_selection_owner(c.atoms.CLIPBOARD)?.reply()?.owner != c.window
            && let Some(old) = offer.take()
        {
            old.current.store(false, Ordering::SeqCst);
        }
        Ok(())
    }

    fn answer(&mut self, e: &SelectionRequestEvent) -> Result<()> {
        let c = self.client;
        // Old programs leave the place out.
        let place = if e.property == NONE { e.target } else { e.property };
        let mut kinds = vec![c.atoms.TARGETS];
        let mut found = None;
        if let Some(o) = &*self.offer.lock().unwrap_or_else(PoisonError::into_inner) {
            kinds.extend(o.contents.iter().map(|(kind, _)| *kind));
            found = o.contents.iter().find(|(k, _)| *k == e.target).map(|(_, b)| b.clone());
        }
        let mut property = place;
        if e.target == c.atoms.TARGETS {
            c.x.change_property32(PropMode::REPLACE, e.requestor, place, AtomEnum::ATOM, &kinds)?;
        } else if let Some(bytes) = found {
            if bytes.len() > PIECE.min(c.x.maximum_request_bytes() / 2) {
                // Told about when a piece has been taken.
                let aux = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
                c.x.change_window_attributes(e.requestor, &aux)?;
                let size = [u32::try_from(bytes.len())?];
                c.x.change_property32(PropMode::REPLACE, e.requestor, place, c.atoms.INCR, &size)?;
                self.sending.retain(|s| (s.to, s.place) != (e.requestor, place));
                let kind = e.target;
                self.sending.push(Sending { to: e.requestor, place, kind, bytes, sent: 0 });
            } else {
                c.x.change_property8(PropMode::REPLACE, e.requestor, place, e.target, &bytes)?;
            }
        } else {
            property = NONE;
        }
        let told = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property,
        };
        c.x.send_event(false, e.requestor, EventMask::NO_EVENT, told)?;
        c.x.flush()?;
        Ok(())
    }

    /// The last piece is empty: that says it is the end.
    fn send_piece(&mut self, to: Window, place: Atom) -> Result<()> {
        let c = self.client;
        let Some(i) = self.sending.iter().position(|s| (s.to, s.place) == (to, place)) else {
            return Ok(());
        };
        let s = &mut self.sending[i];
        let end = s.bytes.len().min(s.sent + PIECE.min(c.x.maximum_request_bytes() / 2));
        let piece = &s.bytes[s.sent..end];
        let done = piece.is_empty();
        c.x.change_property8(PropMode::REPLACE, to, place, s.kind, piece)?;
        c.x.flush()?;
        s.sent = end;
        if done {
            self.sending.remove(i);
        }
        Ok(())
    }
}
