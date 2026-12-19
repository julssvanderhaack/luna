//! `luna-rs --chooser` (CHO-01 to 06): the portal's file chooser on the
//! session bus. Each request is shown by [`Dialogs`] (a window process of
//! its own in real life) and answered when it ends; the request's handle
//! carries `org.freedesktop.impl.portal.Request` while it is open, whose
//! `Close` closes it (CHO-05). The service ends 2 minutes after the last
//! dialog closes (CHO-02).

use crate::chooser::{Closer, Dialogs};
use luna_core::chooser::{self, Filter, Given, Kind, Options, Request, Rule};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};
use zbus::object_server::ObjectServer;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

/// CHO-03: the answers.
const ACCEPTED: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

type Results = HashMap<String, OwnedValue>;

/// How many dialogs are open and since when there are none (CHO-02).
#[derive(Default)]
pub struct Idle {
    state: Mutex<(usize, Option<Instant>)>,
    changed: Condvar,
}

impl Idle {
    fn opened(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.0 += 1;
        }
        self.changed.notify_all();
    }

    fn closed(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.0 = s.0.saturating_sub(1);
            if s.0 == 0 {
                s.1 = Some(Instant::now());
            }
        }
        self.changed.notify_all();
    }

    /// How many are open now.
    pub fn open(&self) -> usize {
        self.state.lock().map_or(0, |s| s.0)
    }

    /// Returns once `idle` has gone by with no dialog open, counted from
    /// now or from when the last one closed.
    pub fn wait(&self, idle: Duration) {
        let Ok(mut s) = self.state.lock() else { return };
        let started = Instant::now();
        loop {
            let since = s.1.unwrap_or(started).max(started);
            let left = idle.saturating_sub(since.elapsed());
            if s.0 == 0 && left.is_zero() {
                return;
            }
            let wait = if s.0 == 0 { left } else { idle };
            match self.changed.wait_timeout(s, wait) {
                Ok((next, _)) => s = next,
                Err(_) => return,
            }
        }
    }
}

/// One answer, from the thread where the dialog ends to the call that
/// waits for it, with no runtime of its own.
struct Slot<T> {
    inner: Mutex<(Option<T>, Option<Waker>)>,
}

impl<T> Slot<T> {
    fn new() -> Arc<Slot<T>> {
        Arc::new(Slot {
            inner: Mutex::new((None, None)),
        })
    }

    fn put(&self, value: T) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.0 = Some(value);
            if let Some(w) = inner.1.take() {
                w.wake();
            }
        }
    }
}

struct Taken<T>(Arc<Slot<T>>);

impl<T> Future for Taken<T> {
    type Output = T;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let Ok(mut inner) = self.0.inner.lock() else { return Poll::Pending };
        match inner.0.take() {
            Some(v) => Poll::Ready(v),
            None => {
                inner.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// CHO-05: what is published at a request's handle while its dialog is open.
struct Handle {
    close: Arc<Closer>,
    closed: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Handle {
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        (self.close)();
    }
}

/// The interface of CHO-01, 03.
pub struct Portal {
    dialogs: Box<dyn Dialogs>,
    idle: Arc<Idle>,
}

impl Portal {
    pub fn new(dialogs: Box<dyn Dialogs>, idle: Arc<Idle>) -> Portal {
        Portal { dialogs, idle }
    }

    async fn ask(&self, server: &ObjectServer, kind: Kind, handle: OwnedObjectPath, title: String, options: Results) -> (u32, Results) {
        let request = Request {
            kind,
            title,
            options: Options::read(kind, given(&options)),
        };
        let slot = Slot::new();
        let put = slot.clone();
        let close = match self.dialogs.show(&request, Box::new(move |answer| put.put(answer))) {
            Ok(close) => Arc::new(close),
            Err(e) => {
                eprintln!("luna-rs --chooser: {e}");
                return (FAILED, Results::new());
            }
        };
        self.idle.opened();
        let closed = Arc::new(AtomicBool::new(false));
        let published = server
            .at(
                &handle,
                Handle {
                    close: close.clone(),
                    closed: closed.clone(),
                },
            )
            .await
            .unwrap_or(false);
        let answer = Taken(slot).await;
        if published {
            let _ = server.remove::<Handle, _>(&handle).await;
        }
        self.idle.closed();
        match answer {
            Some(answer) if !closed.load(Ordering::SeqCst) && !answer.uris.is_empty() => (ACCEPTED, results(&request.options, answer)),
            _ => (CANCELLED, Results::new()),
        }
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Portal {
    async fn open_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: Results,
    ) -> (u32, Results) {
        self.ask(server, Kind::Open, handle, title, options).await
    }

    async fn save_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: Results,
    ) -> (u32, Results) {
        self.ask(server, Kind::Save, handle, title, options).await
    }

    async fn save_files(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: Results,
    ) -> (u32, Results) {
        self.ask(server, Kind::SaveFiles, handle, title, options).await
    }
}

type WireFilter = (String, Vec<(u32, String)>);

fn filter_from_wire((name, rules): WireFilter) -> Filter {
    Filter {
        name,
        rules: rules.iter().filter_map(|(k, p)| Rule::from_wire(*k, p)).collect(),
    }
}

fn filter_to_wire(f: &Filter) -> WireFilter {
    (f.name.clone(), f.rules.iter().map(Rule::to_wire).collect())
}

/// CHO-06: the options as they come; what has another type is as if
/// it were not there.
pub fn given(options: &Results) -> Given {
    fn get<T: TryFrom<OwnedValue>>(o: &Results, key: &str) -> Option<T> {
        o.get(key)?.try_clone().ok()?.try_into().ok()
    }
    Given {
        multiple: get(options, "multiple"),
        directory: get(options, "directory"),
        filters: get::<Vec<WireFilter>>(options, "filters")
            .unwrap_or_default()
            .into_iter()
            .map(filter_from_wire)
            .collect(),
        current_filter: get::<WireFilter>(options, "current_filter").map(filter_from_wire),
        current_name: get(options, "current_name"),
        current_folder: get(options, "current_folder"),
        current_file: get(options, "current_file"),
        accept_label: get(options, "accept_label"),
        files: get(options, "files").unwrap_or_default(),
    }
}

/// CHO-04: `uris` and, with filters, the one chosen.
pub fn results(options: &Options, answer: chooser::Answer) -> Results {
    let mut out = Results::new();
    if let Ok(v) = OwnedValue::try_from(Value::from(answer.uris)) {
        out.insert("uris".into(), v);
    }
    if let Some(f) = answer.filter.and_then(|i| options.filters.get(i)) {
        if let Ok(v) = OwnedValue::try_from(Value::from(zbus::zvariant::Structure::from(filter_to_wire(f)))) {
            out.insert("current_filter".into(), v);
        }
    }
    out
}

/// CHO-01, 02: owns the name on the session bus, serves until no dialog
/// has been open for `IDLE`. The exit code: 1 if it could not register.
pub fn serve(dialogs: Box<dyn Dialogs>) -> i32 {
    let idle = Arc::new(Idle::default());
    let built = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.serve_at(chooser::OBJECT, Portal::new(dialogs, idle.clone())))
        .and_then(|b| b.name(chooser::SERVICE))
        .and_then(|b| b.build());
    let _connection = match built {
        Ok(c) => c,
        Err(e) => {
            eprintln!("luna-rs --chooser: {}: {e}", chooser::SERVICE);
            return 1;
        }
    };
    idle.wait(chooser::IDLE);
    0
}

#[cfg(test)]
#[path = "chooser_bus_tests.rs"]
mod tests;
