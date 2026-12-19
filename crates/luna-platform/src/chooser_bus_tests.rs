//! The service, called as the portal calls it, over a socket pair of the
//! test's own: no session bus, no name owned, no window. The dialogs are
//! a fake that answers what each test says.

use super::*;
use crate::chooser::Done;
use luna_core::chooser::Answer;
use std::sync::mpsc;

/// What the fake was asked and how to end each request.
#[derive(Default)]
struct Fake {
    asked: Mutex<Vec<Request>>,
    /// The `done` of each open request, to end it from the test.
    open: Mutex<Vec<Done>>,
    /// Answers given at once, in order, instead of waiting.
    at_once: Mutex<Vec<Option<Answer>>>,
    closed: Arc<AtomicBool>,
    shown: Mutex<Option<mpsc::Sender<()>>>,
}

struct Shared(Arc<Fake>);

impl Dialogs for Shared {
    fn show(&self, request: &Request, done: Done) -> Result<Closer, String> {
        let fake = &self.0;
        fake.asked.lock().unwrap().push(request.clone());
        let now = {
            let mut at_once = fake.at_once.lock().unwrap();
            (!at_once.is_empty()).then(|| at_once.remove(0))
        };
        match now {
            Some(answer) => done(answer),
            None => fake.open.lock().unwrap().push(done),
        }
        if let Some(tx) = fake.shown.lock().unwrap().as_ref() {
            let _ = tx.send(());
        }
        let (fake2, closed) = (fake.clone(), fake.closed.clone());
        Ok(Box::new(move || {
            closed.store(true, Ordering::SeqCst);
            // As the real window: killed, it answers nothing.
            if let Some(done) = fake2.open.lock().unwrap().pop() {
                done(None);
            }
        }))
    }
}

/// A service and a client joined by a socket pair.
fn pair(fake: Arc<Fake>) -> (zbus::blocking::Connection, zbus::blocking::Connection, Arc<Idle>) {
    let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
    a.set_nonblocking(true).unwrap();
    b.set_nonblocking(true).unwrap();
    let idle = Arc::new(Idle::default());
    let portal = Portal::new(Box::new(Shared(fake)), idle.clone());
    let guid = zbus::Guid::generate();
    let (server, client) = zbus::block_on(async move {
        let a = tokio::net::UnixStream::from_std(a).unwrap();
        let b = tokio::net::UnixStream::from_std(b).unwrap();
        let server = zbus::connection::Builder::unix_stream(a)
            .server(guid)
            .unwrap()
            .p2p()
            .serve_at(chooser::OBJECT, portal)
            .unwrap()
            .build();
        let client = zbus::connection::Builder::unix_stream(b).p2p().build();
        let (server, client) = futures_join(server, client).await;
        (server.unwrap(), client.unwrap())
    });
    (server.into(), client.into(), idle)
}

/// Both at once: each side's handshake waits for the other.
async fn futures_join<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    let (mut ra, mut rb) = (None, None);
    std::future::poll_fn(move |cx| {
        if ra.is_none() {
            if let Poll::Ready(v) = a.as_mut().poll(cx) {
                ra = Some(v);
            }
        }
        if rb.is_none() {
            if let Poll::Ready(v) = b.as_mut().poll(cx) {
                rb = Some(v);
            }
        }
        if ra.is_some() && rb.is_some() {
            Poll::Ready((ra.take().unwrap(), rb.take().unwrap()))
        } else {
            Poll::Pending
        }
    })
    .await
}

fn v<T: Into<Value<'static>>>(x: T) -> OwnedValue {
    OwnedValue::try_from(x.into()).unwrap()
}

fn call(client: &zbus::blocking::Connection, method: &str, handle: &str, title: &str, options: Results) -> (u32, Results) {
    let handle = OwnedObjectPath::try_from(handle).unwrap();
    let reply = client
        .call_method(
            None::<&str>,
            chooser::OBJECT,
            Some(chooser::INTERFACE),
            method,
            &(handle, "org.example.App", "", title, options),
        )
        .unwrap();
    reply.body().deserialize().unwrap()
}

fn images() -> OwnedValue {
    let filters: Vec<WireFilter> = vec![
        ("Imágenes".into(), vec![(0, "*.png".into()), (1, "image/jpeg".into())]),
        ("Textos".into(), vec![(1, "text/*".into())]),
    ];
    v(filters)
}

#[test]
fn cho_03_04_06_open_file_answers_what_the_dialog_chose() {
    let fake = Arc::new(Fake::default());
    fake.at_once.lock().unwrap().push(Some(Answer {
        uris: vec!["file:///tmp/una%20foto.png".into()],
        filter: Some(1),
    }));
    let (_server, client, idle) = pair(fake.clone());
    let mut options = Results::new();
    options.insert("multiple".into(), v(true));
    options.insert("filters".into(), images());
    options.insert(
        "current_filter".into(),
        v(Structure::from(filter_to_wire(&filter_from_wire((
            "Textos".into(),
            vec![(1, "text/*".into())],
        ))))),
    );
    options.insert("current_folder".into(), v(b"/tmp\0".to_vec()));
    options.insert("accept_label".into(), v("_Abrir"));
    options.insert("current_name".into(), v("no se lee en OpenFile"));
    let (response, results) = call(&client, "OpenFile", "/org/freedesktop/portal/desktop/request/1_1/t1", "Elige una foto", options);
    assert_eq!(response, 0);
    let uris: Vec<String> = results["uris"].try_clone().unwrap().try_into().unwrap();
    assert_eq!(uris, vec!["file:///tmp/una%20foto.png".to_string()]);
    let current: WireFilter = results["current_filter"].try_clone().unwrap().try_into().unwrap();
    assert_eq!(current, ("Textos".to_string(), vec![(1, "text/*".to_string())]));
    // What the dialog was asked (CHO-06).
    let asked = fake.asked.lock().unwrap()[0].clone();
    assert_eq!(asked.kind, Kind::Open);
    assert_eq!(asked.title, "Elige una foto");
    assert!(asked.options.multiple && !asked.options.directory);
    assert_eq!(asked.options.filters.len(), 2);
    assert_eq!(asked.options.current_filter.as_deref(), Some("Textos"));
    assert_eq!(asked.options.current_folder, Some(PathBuf::from("/tmp")));
    assert_eq!(asked.options.accept_label, "Abrir");
    assert_eq!(asked.options.current_name, "");
    assert_eq!(idle.open(), 0, "the dialog is over");
}

use std::path::PathBuf;
use zbus::zvariant::Structure;

#[test]
fn cho_03_cancelled_is_1_with_nothing() {
    let fake = Arc::new(Fake::default());
    fake.at_once.lock().unwrap().push(None);
    let (_server, client, _) = pair(fake.clone());
    let (response, results) = call(&client, "SaveFile", "/org/freedesktop/portal/desktop/request/1_1/t2", "", Results::new());
    assert_eq!(response, 1);
    assert!(results.is_empty());
    assert_eq!(fake.asked.lock().unwrap()[0].kind, Kind::Save);
}

#[test]
fn cho_04_without_filters_no_current_filter() {
    let fake = Arc::new(Fake::default());
    fake.at_once.lock().unwrap().push(Some(Answer {
        uris: vec!["file:///tmp/a".into(), "file:///tmp/b".into()],
        filter: None,
    }));
    let (_server, client, _) = pair(fake.clone());
    let mut options = Results::new();
    options.insert("files".into(), v(vec![b"/home/x/a\0".to_vec(), b"b\0".to_vec()]));
    options.insert("filters".into(), images()); // not read in SaveFiles
    let (response, results) = call(&client, "SaveFiles", "/org/freedesktop/portal/desktop/request/1_1/t3", "", options);
    assert_eq!(response, 0);
    assert!(!results.contains_key("current_filter"));
    let asked = fake.asked.lock().unwrap()[0].clone();
    assert_eq!(asked.kind, Kind::SaveFiles);
    assert!(asked.options.filters.is_empty());
    assert_eq!(asked.options.files, vec![std::ffi::OsString::from("a"), "b".into()]);
}

#[test]
fn cho_05_close_on_the_handle_closes_the_dialog_and_answers_1() {
    let fake = Arc::new(Fake::default());
    let (tx, rx) = mpsc::channel();
    *fake.shown.lock().unwrap() = Some(tx);
    let (_server, client, idle) = pair(fake.clone());
    let handle = "/org/freedesktop/portal/desktop/request/1_1/t4";
    let asking = client.clone();
    let answer = std::thread::spawn(move || call(&asking, "OpenFile", handle, "", Results::new()));
    rx.recv_timeout(Duration::from_secs(10)).expect("the dialog is shown");
    // The handle is published a moment after the dialog is shown.
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let closed = client.call_method(None::<&str>, handle, Some("org.freedesktop.impl.portal.Request"), "Close", &());
        if closed.is_ok() {
            break;
        }
        assert!(Instant::now() < end, "Close never got there: {closed:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    let (response, results) = answer.join().unwrap();
    assert_eq!(response, 1);
    assert!(results.is_empty());
    assert!(fake.closed.load(Ordering::SeqCst), "the window was closed");
    assert_eq!(idle.open(), 0);
    // And the handle is gone with it.
    let again = client.call_method(None::<&str>, handle, Some("org.freedesktop.impl.portal.Request"), "Close", &());
    assert!(again.is_err());
}

#[test]
fn cho_02_several_dialogs_at_once() {
    let fake = Arc::new(Fake::default());
    let (tx, rx) = mpsc::channel();
    *fake.shown.lock().unwrap() = Some(tx);
    let (_server, client, idle) = pair(fake.clone());
    let calls: Vec<_> = (0..2)
        .map(|i| {
            let c = client.clone();
            std::thread::spawn(move || call(&c, "OpenFile", &format!("/org/freedesktop/portal/desktop/request/1_1/m{i}"), "", Results::new()))
        })
        .collect();
    for _ in 0..2 {
        rx.recv_timeout(Duration::from_secs(10)).expect("both are shown");
    }
    // «Shown» is said from inside `show`; the dialog is counted as open
    // just after it, so the count may come a moment later.
    let deadline = Instant::now() + Duration::from_secs(10);
    while idle.open() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(idle.open(), 2, "neither waits for the other");
    for done in fake.open.lock().unwrap().drain(..) {
        done(Some(Answer {
            uris: vec!["file:///tmp/x".into()],
            filter: None,
        }));
    }
    for c in calls {
        assert_eq!(c.join().unwrap().0, 0);
    }
    assert_eq!(idle.open(), 0);
}

#[test]
fn cho_02_it_ends_when_no_dialog_has_been_open_for_the_idle_time() {
    let idle = Arc::new(Idle::default());
    // With none open it ends after the time, counted from the start.
    let started = Instant::now();
    idle.wait(Duration::from_millis(100));
    assert!(started.elapsed() >= Duration::from_millis(100));
    // With one open it does not end; once it closes, the time counts again.
    idle.opened();
    let waiting = idle.clone();
    let ended = std::thread::spawn(move || {
        waiting.wait(Duration::from_millis(100));
        Instant::now()
    });
    std::thread::sleep(Duration::from_millis(300));
    let closed = Instant::now();
    idle.closed();
    let at = ended.join().unwrap();
    assert!(at >= closed + Duration::from_millis(100), "it waited for the dialog and then the idle time");
}

#[test]
fn a_dialog_that_cannot_be_shown_answers_2() {
    struct Broken;
    impl Dialogs for Broken {
        fn show(&self, _: &Request, _: Done) -> Result<Closer, String> {
            Err("no window".into())
        }
    }
    let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
    a.set_nonblocking(true).unwrap();
    b.set_nonblocking(true).unwrap();
    let portal = Portal::new(Box::new(Broken), Arc::new(Idle::default()));
    let (_server, client) = zbus::block_on(async move {
        let a = tokio::net::UnixStream::from_std(a).unwrap();
        let b = tokio::net::UnixStream::from_std(b).unwrap();
        let server = zbus::connection::Builder::unix_stream(a)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p()
            .serve_at(chooser::OBJECT, portal)
            .unwrap()
            .build();
        let client = zbus::connection::Builder::unix_stream(b).p2p().build();
        let (s, c) = futures_join(server, client).await;
        (s.unwrap(), c.unwrap())
    });
    let client: zbus::blocking::Connection = client.into();
    let (response, _) = call(&client, "OpenFile", "/org/freedesktop/portal/desktop/request/1_1/t5", "", Results::new());
    assert_eq!(response, 2);
}
