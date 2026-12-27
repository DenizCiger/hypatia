//! The Wayland side against a stand-in compositor in this process, which speaks the real protocol over a
//! socket pair. Nothing of the desktop is used.

#![cfg(target_os = "linux")]

use hypatia_clipboard::{Clipboard, Dropped, on_drop, text};
use smithay_clipboard::client as cl;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wayland_server::backend::{ClientData, ObjectId};
use wayland_server::protocol::{
    wl_compositor, wl_data_device, wl_data_device_manager as manager, wl_data_offer,
    wl_data_source, wl_keyboard, wl_pointer, wl_region, wl_seat, wl_surface,
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource,
};

/// What another program offers: its kinds, and whether it answers.
#[derive(Clone)]
struct Theirs {
    kinds: Vec<(&'static str, Vec<u8>)>,
    answers: bool,
}

#[derive(Default)]
struct Compositor {
    keyboard: Option<wl_keyboard::WlKeyboard>,
    device: Option<wl_data_device::WlDataDevice>,
    surface: Option<wl_surface::WlSurface>,
    /// What the program under test has copied, with its kinds.
    source: Option<wl_data_source::WlDataSource>,
    kinds: Vec<(ObjectId, String)>,
    /// What it did with an offer.
    log: Arc<Mutex<Vec<String>>>,
    /// Pipes nobody writes to.
    open: Vec<OwnedFd>,
}

struct Nobody;
impl ClientData for Nobody {}

macro_rules! global {
    ($object:ty, |$r:ident| $then:expr) => {
        impl GlobalDispatch<$object, ()> for Compositor {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                new: New<$object>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                let $r = init.init(new, ());
                $then
            }
        }
    };
}
global!(wl_compositor::WlCompositor, |_r| ());
global!(manager::WlDataDeviceManager, |_r| ());
global!(wl_seat::WlSeat, |r| r
    .capabilities(wl_seat::Capability::Keyboard | wl_seat::Capability::Pointer));

macro_rules! requests {
    ($object:ty, $data:ty, |$state:ident, $r:ident, $request:ident, $d:ident, $init:ident| $then:expr) => {
        impl Dispatch<$object, $data> for Compositor {
            fn request(
                $state: &mut Self,
                _: &Client,
                $r: &$object,
                $request: <$object as Resource>::Request,
                $d: &$data,
                _: &DisplayHandle,
                $init: &mut DataInit<'_, Self>,
            ) {
                $then
            }
        }
    };
}
requests!(wl_keyboard::WlKeyboard, (), |_s, _r, _q, _d, _i| ());
requests!(wl_pointer::WlPointer, (), |_s, _r, _q, _d, _i| ());
requests!(wl_surface::WlSurface, (), |_s, _r, _q, _d, _i| ());
requests!(wl_region::WlRegion, (), |_s, _r, _q, _d, _i| ());
requests!(wl_compositor::WlCompositor, (), |state, _r, request, _d, init| match request {
    wl_compositor::Request::CreateSurface { id } => state.surface = Some(init.init(id, ())),
    wl_compositor::Request::CreateRegion { id } => drop(init.init(id, ())),
    _ => {}
});
requests!(wl_seat::WlSeat, (), |state, _r, request, _d, init| match request {
    wl_seat::Request::GetKeyboard { id } => state.keyboard = Some(init.init(id, ())),
    wl_seat::Request::GetPointer { id } => drop(init.init(id, ())),
    _ => {}
});
requests!(manager::WlDataDeviceManager, (), |state, _r, request, _d, init| match request {
    manager::Request::CreateDataSource { id } => drop(init.init(id, ())),
    manager::Request::GetDataDevice { id, .. } => {
        assert!(state.device.is_none(), "a compositor may only serve the first one");
        state.device = Some(init.init(id, ()));
    }
    _ => {}
});
requests!(wl_data_source::WlDataSource, (), |state, r, request, _d, _i| {
    if let wl_data_source::Request::Offer { mime_type } = request {
        state.kinds.push((r.id(), mime_type));
    }
});
requests!(wl_data_device::WlDataDevice, (), |state, _r, request, _d, _i| {
    if let wl_data_device::Request::SetSelection { source, .. } = request {
        if let Some(old) = state.source.take() {
            old.cancelled();
        }
        state.source = source;
    }
});
requests!(wl_data_offer::WlDataOffer, Theirs, |state, _r, request, theirs, _i| {
    let said = match request {
        wl_data_offer::Request::Receive { mime_type, fd } => {
            let found = theirs.kinds.iter().find(|(k, _)| *k == mime_type);
            match found.map(|(_, bytes)| bytes.clone()) {
                Some(bytes) if theirs.answers => {
                    // As another program does: from its own thread, in its own time.
                    std::thread::spawn(move || std::fs::File::from(fd).write_all(&bytes));
                }
                _ if theirs.answers => {}
                _ => state.open.push(fd),
            }
            format!("receive {mime_type}")
        }
        wl_data_offer::Request::Accept { mime_type, .. } => format!("accept {mime_type:?}"),
        wl_data_offer::Request::Finish => "finish".into(),
        wl_data_offer::Request::Destroy => "destroy".into(),
        _ => return,
    };
    state.log.lock().unwrap().push(said);
});

type Order = Box<dyn FnOnce(&mut Compositor, &DisplayHandle) + Send>;

/// Runs the compositor until the orders end.
fn serve(stream: UnixStream, orders: Receiver<Order>, log: Arc<Mutex<Vec<String>>>) {
    let mut display = Display::<Compositor>::new().unwrap();
    let mut handle = display.handle();
    handle.create_global::<Compositor, wl_compositor::WlCompositor, _>(4, ());
    handle.create_global::<Compositor, wl_seat::WlSeat, _>(5, ());
    handle.create_global::<Compositor, manager::WlDataDeviceManager, _>(3, ());
    handle.insert_client(stream, Arc::new(Nobody)).unwrap();
    let mut state = Compositor { log, ..Compositor::default() };
    loop {
        display.dispatch_clients(&mut state).unwrap();
        match orders.try_recv() {
            Ok(order) => order(&mut state, &handle),
            Err(TryRecvError::Disconnected) => return,
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(1)),
        }
        display.flush_clients().unwrap();
    }
}

fn offer_to(s: &Compositor, handle: &DisplayHandle, theirs: Theirs) -> wl_data_offer::WlDataOffer {
    let device = s.device.as_ref().unwrap();
    let client = device.client().unwrap();
    let kinds: Vec<_> = theirs.kinds.iter().map(|(k, _)| (*k).to_owned()).collect();
    let version = device.version();
    let offer = client
        .create_resource::<wl_data_offer::WlDataOffer, _, Compositor>(handle, version, theirs)
        .unwrap();
    device.data_offer(&offer);
    kinds.into_iter().for_each(|k| offer.offer(k));
    offer
}

/// The program under test: a window's connection with one surface.
struct Program;
impl cl::Dispatch<cl::protocol::wl_registry::WlRegistry, cl::globals::GlobalListContents>
    for Program
{
    fn event(
        _: &mut Self,
        _: &cl::protocol::wl_registry::WlRegistry,
        _: cl::protocol::wl_registry::Event,
        _: &cl::globals::GlobalListContents,
        _: &cl::Connection,
        _: &cl::QueueHandle<Self>,
    ) {
    }
}
cl::delegate_noop!(Program: cl::protocol::wl_compositor::WlCompositor);
cl::delegate_noop!(Program: ignore cl::protocol::wl_surface::WlSurface);

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(5), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Let the compositor do something and get its answer.
fn order<T: Send + 'static>(
    tx: &Sender<Order>,
    f: impl FnOnce(&mut Compositor, &DisplayHandle) -> T + Send + 'static,
) -> T {
    let (done, wait) = channel();
    tx.send(Box::new(move |s, h| {
        let _ = done.send(f(s, h));
    }))
    .unwrap();
    wait.recv_timeout(Duration::from_secs(5)).unwrap()
}

#[test]
fn copies_pastes_and_takes_dropped_files() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let (tx, orders) = channel::<Order>();
    let log = Arc::new(Mutex::new(vec![]));
    let logged = log.clone();
    let compositor = std::thread::spawn(move || serve(theirs, orders, logged));

    let connection = cl::Connection::from_socket(ours).expect("needs libwayland-client");
    let (globals, mut queue) = cl::globals::registry_queue_init::<Program>(&connection).unwrap();
    let make: cl::protocol::wl_compositor::WlCompositor =
        globals.bind(&queue.handle(), 1..=4, ()).unwrap();
    let _surface = make.create_surface(&queue.handle(), ());
    queue.roundtrip(&mut Program).unwrap();
    // As the GUI library does. Without it `Clipboard` would look for the desktop's X11.
    let library = smithay_clipboard::Clipboard::from_connection(connection.clone());
    assert!(smithay_clipboard::shared::connected());
    let mut clipboard = Clipboard::default();
    until("no data device", || order(&tx, |s, _| s.device.is_some() && s.keyboard.is_some()));

    // Without the keyboard nothing can be copied; then the window gets it, and a key is pressed.
    clipboard.offer(text("zu früh"));
    until("not refused", || !clipboard.is_ours());
    order(&tx, |s, _| {
        let keyboard = s.keyboard.as_ref().unwrap();
        keyboard.enter(1, s.surface.as_ref().unwrap(), vec![]);
        keyboard.key(2, 0, 46, wl_keyboard::KeyState::Pressed);
        // What it can type, and that its second layout is switched on.
        let path = std::env::temp_dir().join(format!("hypatia-keymap-{}", std::process::id()));
        std::fs::write(&path, b"xkb_keymap {}\0").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        keyboard.keymap(wl_keyboard::KeymapFormat::XkbV1, file.as_fd(), 14);
        std::fs::remove_file(path).unwrap();
        keyboard.modifiers(3, 0, 0, 0, 1);
    });
    let told = |c: &mut Clipboard| match c.keyboard() {
        Some((hypatia_clipboard::Keyboard::Keymap(k, _), 1)) => *k == *"xkb_keymap {}",
        _ => false,
    };
    until("no keyboard", || told(&mut clipboard));

    // Copied in several kinds, a large one among them.
    let large: Vec<u8> = (0..3_000_001u32).map(|i| (i % 251) as u8).collect();
    let mut contents = text("größer");
    contents.push(("image/png".into(), large.clone().into()));
    assert!(clipboard.offer(contents));
    until("nothing copied", || order(&tx, |s, _| s.source.is_some()));
    let kinds = order(&tx, |s, _| {
        let id = s.source.as_ref().unwrap().id();
        s.kinds.iter().filter(|(i, _)| *i == id).map(|(_, k)| k.clone()).collect::<Vec<_>>()
    });
    assert!(kinds.contains(&"image/png".to_owned()) && kinds.contains(&"UTF8_STRING".to_owned()));
    assert!(clipboard.is_ours());
    let ask = |kind: &'static str| {
        let (mut read, write) = std::io::pipe().unwrap();
        order(&tx, move |s, _| s.source.as_ref().unwrap().send(kind.into(), write.as_fd()));
        let mut bytes = vec![];
        read.read_to_end(&mut bytes).unwrap();
        bytes
    };
    assert_eq!(ask("text/plain;charset=utf-8"), "größer".as_bytes());
    assert!(ask("image/png") == large);
    assert!(ask("image/gif").is_empty());
    // A text field of the GUI library copies.
    library.store("Feld");
    until("still ours", || !clipboard.is_ours());
    assert_eq!(ask("UTF8_STRING"), b"Feld");

    // Another program has copied.
    let copied = |t: Theirs| {
        order(&tx, move |s, h| {
            let offer = offer_to(s, h, t);
            s.device.as_ref().unwrap().selection(Some(&offer));
        });
        std::thread::sleep(Duration::from_millis(30));
    };
    let kinds =
        vec![("image/png", large.clone()), ("text/plain", b"fremd".to_vec()), ("x", vec![])];
    copied(Theirs { kinds, answers: true });
    assert_eq!(clipboard.kinds(), ["image/png", "text/plain", "x"]);
    assert_eq!(clipboard.read("text/plain", 100).as_deref(), Some(&b"fremd"[..]));
    assert!(clipboard.read("image/png", 1 << 24).as_ref() == Some(&large));
    assert_eq!(clipboard.read("image/png", 1 << 20), None);
    assert_eq!(clipboard.read("x", 100), Some(vec![]));
    assert_eq!(library.load().unwrap(), "fremd");
    // One that never answers: that takes three seconds, and the next one works.
    copied(Theirs { kinds: vec![("text/plain", vec![])], answers: false });
    let start = Instant::now();
    assert_eq!(clipboard.read("text/plain", 100), None);
    assert!(start.elapsed() < Duration::from_secs(4));
    copied(Theirs { kinds: vec![("text/plain", b"wieder".to_vec())], answers: true });
    assert_eq!(clipboard.read("text/plain", 100).as_deref(), Some(&b"wieder"[..]));

    // Dragged over the window and dropped: first a text, which is not taken, then files.
    let (dropped, drops) = channel();
    on_drop(move |d| dropped.send(d).unwrap());
    let drag = |kind: &'static str, bytes: &'static [u8]| {
        log.lock().unwrap().clear();
        order(&tx, move |s, h| {
            let offer =
                offer_to(s, h, Theirs { kinds: vec![(kind, bytes.to_vec())], answers: true });
            offer.source_actions(manager::DndAction::Copy | manager::DndAction::Move);
            let device = s.device.as_ref().unwrap();
            device.enter(7, s.surface.as_ref().unwrap(), 10.0, 20.0, Some(&offer));
            device.motion(0, 30.5, 40.25);
        });
        std::thread::sleep(Duration::from_millis(30));
        order(&tx, |s, _| s.device.as_ref().unwrap().drop());
    };
    drag("text/plain", b"nur Text");
    assert!(drops.recv_timeout(Duration::from_millis(200)).is_err());
    assert!(!log.lock().unwrap().iter().any(|l| l.starts_with("accept Some")));
    order(&tx, |s, _| s.device.as_ref().unwrap().leave());
    for _ in 0..2 {
        drag("text/uri-list", b"file:///tmp/a%20b.png\r\n");
        let got = drops.recv_timeout(Duration::from_secs(3)).unwrap();
        let uris = "file:///tmp/a%20b.png\r\n".to_owned();
        assert_eq!(got, Dropped { uris, x: 30.5, y: 40.25 });
        until("not finished", || log.lock().unwrap().iter().any(|l| l == "finish"));
        std::thread::sleep(Duration::from_millis(30));
        let log = log.lock().unwrap().clone();
        let did = |what: &str| log.iter().position(|l| l == what);
        assert!(did("accept Some(\"text/uri-list\")") < did("receive text/uri-list"), "{log:?}");
        assert!(did("receive text/uri-list") < did("finish"), "{log:?}");
        // The first one may be about the offer before.
        assert!(did("finish") < log.iter().rposition(|l| l == "destroy"), "{log:?}");
    }
    // The connection is still fine.
    queue.roundtrip(&mut Program).unwrap();
    drop(library);
    assert!(!smithay_clipboard::shared::connected());
    drop(tx);
    compositor.join().unwrap();
}
