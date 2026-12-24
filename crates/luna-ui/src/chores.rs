//! Lo que se hace en segundo plano y no es mover archivos (comprimir, cifrar, git…): lleva su
//! ficha en la barra de estado, por donde se cancela, y al acabar lo cuenta.

use crate::app::{Action, Dialog, LunaApp, Msg};
use crossbeam_channel::{Receiver, TryRecvError};
use luna_core::bg::{Cancel, Task, Waker};
use luna_core::i18n::tr;
use luna_core::ops::Progress;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Desde aquí van sus números: los de los trabajos no llegan tan alto.
const FIRST: u64 = 1 << 32;
/// Lo que acaba antes no llega a tener ficha: sería un parpadeo.
const QUICK: Duration = Duration::from_millis(250);

/// Cómo ha acabado.
#[derive(Debug, Default)]
pub struct Done {
    /// Lo que se dice en la barra de estado.
    pub status: String,
    /// Lo creado: queda seleccionado, si está en la carpeta que se ve.
    pub created: Vec<PathBuf>,
    /// El título de la ventana de avisos y lo que cuenta, si algo ha ido mal.
    pub notice: Option<(String, Vec<String>)>,
    /// Lo que se hace después (volver a abrir una ventana).
    pub after: Option<Action>,
}

impl Done {
    pub fn ok(status: String) -> Done {
        Done { status, ..Default::default() }
    }

    /// No ha podido ser: `status`, en la barra; y `why`, en una ventana con ese título. Si es
    /// porque se ha cancelado, no hace falta ventana.
    pub fn failed(task: &Task, title: String, status: String, why: Vec<String>) -> Done {
        if task.is_cancelled() {
            return Done::ok(tr("Cancelado."));
        }
        Done { status, notice: Some((title, why)), ..Default::default() }
    }
}

/// Algo en marcha.
pub struct Chore {
    pub id: u64,
    title: String,
    task: Task,
    since: Instant,
}

impl Chore {
    pub fn cancel(&self) {
        self.task.cancel.cancel();
    }

    pub fn progress(&self) -> Option<(u64, Progress, Cancel)> {
        let elapsed = self.since.elapsed();
        if elapsed < QUICK {
            return None;
        }
        let (done, total) = self.task.progress();
        let p = Progress { transfer: self.task.transfer(), title: self.title.clone(), counting: total == 0, bytes_done: done, bytes_total: total, ..Default::default() };
        crate::transfers::visible(&p, elapsed).then(|| (self.id, p, self.task.cancel.clone()))
    }
}

impl LunaApp {
    /// Hace `work` en otro hilo, con `title` en la barra de estado.
    pub fn chore(&mut self, title: String, work: impl FnOnce(&Task) -> Done + Send + 'static) {
        self.last_chore += 1;
        let (id, task) = (FIRST + self.last_chore, Task::default());
        let (tx, waker, t) = (self.tx.clone(), self.waker.clone(), task.clone());
        std::thread::spawn(move || {
            let _com = luna_platform::ComGuard::new();
            let done = catch_unwind(AssertUnwindSafe(|| work(&t))).unwrap_or_else(|_| Done::ok(tr("Luna ha fallado al hacerlo.")));
            let _ = tx.send(Msg::Chore { id, done });
            waker();
        });
        self.set_status(title.clone());
        self.chores.push(Chore { id, title, task, since: Instant::now() });
    }

    /// ¿Se está haciendo ya?
    pub fn busy_with(&self, title: &str) -> bool {
        self.chores.iter().any(|c| c.title == title)
    }

    pub fn chore_finished(&mut self, ctx: &egui::Context, id: u64, done: Done) {
        if let Some(chore) = self.chores.iter().find(|c| c.id == id) {
            let paths = done.created.iter().cloned().map(|path| (PathBuf::new(), path)).collect();
            let errors = done.notice.as_ref().map(|(_, errors)| errors.clone()).unwrap_or_default();
            self.record_operation(chore.title.clone(), done.status.clone(), paths, errors);
        }
        self.chores.retain(|c| c.id != id);
        // Puede haber cambiado el sitio que queda en algún disco.
        self.system_changed(luna_platform::SystemChange::Drives, false);
        self.select_new(done.created);
        self.reread_props();
        self.reload_soon();
        // Puede haber claves nuevas.
        let waker = self.waker.clone();
        for d in self.windows() {
            if let Dialog::Crypt(w) = d {
                w.reload(&waker);
            }
        }
        if !done.status.is_empty() {
            self.set_status(done.status);
        }
        if let Some(a) = done.after {
            self.apply(ctx, a);
        }
        if let Some((title, why)) = done.notice {
            self.errors(title, why);
        }
    }
}

/// Algo que una ventana o un menú lee en otro hilo. Si se cierra antes, deja de leerse.
pub struct Load<T> {
    rx: Receiver<T>,
    task: Task,
    value: Option<T>,
}

impl<T: Send + 'static> Load<T> {
    pub fn new(waker: &Waker, work: impl FnOnce(&Task) -> T + Send + 'static) -> Load<T> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let (task, waker) = (Task::default(), waker.clone());
        let t = task.clone();
        std::thread::spawn(move || {
            let _com = luna_platform::ComGuard::new();
            let _ = tx.send(work(&t));
            waker();
        });
        Load { rx, task, value: None }
    }

    /// Lo leído, o nada si aún no está.
    pub fn get(&mut self) -> Option<&mut T> {
        if self.value.is_none() {
            self.value = self.rx.try_recv().ok();
        }
        self.value.as_mut()
    }

    /// Se lleva lo leído, si ya está.
    pub fn take(&mut self) -> Option<T> {
        self.get();
        self.value.take()
    }
}

impl<T> Drop for Load<T> {
    fn drop(&mut self) {
        self.task.cancel.cancel();
    }
}

/// Lo mismo, cuando va llegando a trozos.
pub struct Feed<T> {
    rx: Receiver<T>,
    task: Task,
}

impl<T: Send + 'static> Feed<T> {
    pub fn new(waker: &Waker, work: impl FnOnce(&Task, &(dyn Fn(T) + Sync)) + Send + 'static) -> Feed<T> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let (task, waker) = (Task::default(), waker.clone());
        let t = task.clone();
        std::thread::spawn(move || {
            let _com = luna_platform::ComGuard::new();
            let say = |part: T| {
                let _ = tx.send(part);
                waker();
            };
            // Un archivo estropeado puede con cualquier lector: se queda con lo que haya dado.
            let _ = catch_unwind(AssertUnwindSafe(|| work(&t, &say)));
            drop(tx);
            waker();
        });
        Feed { rx, task }
    }

    /// Lo siguiente que haya llegado. `Disconnected`: ya no queda más.
    pub fn next(&self) -> Result<T, TryRecvError> {
        self.rx.try_recv()
    }
}

impl<T> Drop for Feed<T> {
    fn drop(&mut self) {
        self.task.cancel.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::Win;

    fn run(w: &mut Win, work: impl FnOnce(&Task) -> Done + Send + 'static) {
        w.app.chore("Haciendo algo…".into(), work);
        assert_eq!(w.app.status.as_ref().unwrap().0, "Haciendo algo…");
    }

    fn status(w: &Win) -> &str {
        w.app.status.as_ref().map_or("", |s| s.0.as_str())
    }

    /// Lo creado queda seleccionado y lo que va mal se cuenta.
    #[test]
    fn como_acaba() {
        let mut w = Win::new(&["a.txt"]);
        let new = w.tmp.path().join("carpeta").join("nuevo.txt");
        let path = new.clone();
        run(&mut w, move |_| {
            std::fs::write(&path, "x").unwrap();
            Done { status: "Hecho".into(), created: vec![path], ..Default::default() }
        });
        w.until("lo creado", |a| a.chores.is_empty() && !a.pane().loading && a.pane().visible.len() == 2);
        w.send(vec![]);
        assert_eq!((w.chosen(), status(&w)), (vec!["nuevo.txt".to_string()], "Hecho"));

        run(&mut w, |t| Done::failed(t, "Algo".into(), "Ha fallado".into(), vec!["porque sí".into()]));
        w.until("el fallo", |a| a.chores.is_empty());
        assert_eq!(status(&w), "Ha fallado");
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { title, items }) if title == "Algo" && items == &["porque sí"]));
    }

    /// Lo largo lleva su ficha, con cuánto va, y la × lo cancela; lo corto no llega a verse.
    #[test]
    fn la_ficha_y_cancelar() {
        let mut w = Win::new(&["a.txt"]);
        run(&mut w, |t| {
            t.set_total(200);
            t.set_done(50);
            while !t.is_cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            Done::failed(t, "Algo".into(), "Ha fallado".into(), vec![])
        });
        assert!(w.app.job_progress().is_empty());
        w.until("la ficha", |a| a.job_progress().iter().any(|(_, p, _)| p.bytes_done == 50));
        let seen = w.send(vec![]);
        assert!(seen.iter().any(|(s, _)| s == "25 %") && seen.iter().any(|(s, _)| s == "Haciendo algo…"), "{seen:?}");
        w.app.job_progress()[0].2.cancel();
        w.until("que pare", |a| a.chores.is_empty());
        assert!(status(&w) == "Cancelado." && w.app.dialog.is_none());
    }

    /// Un fallo de los gordos no la deja en marcha para siempre. Y al cerrar Luna se espera a
    /// que quite lo que tenía a medias.
    #[test]
    fn al_cerrar() {
        let mut w = Win::new(&["a.txt"]);
        run(&mut w, |_| panic!("de prueba"));
        w.until("que acabe", |a| a.chores.is_empty());
        assert_eq!(status(&w), "Luna ha fallado al hacerlo.");
        let half = w.tmp.path().join("a medias");
        let path = half.clone();
        run(&mut w, move |t| {
            std::fs::write(&path, "x").unwrap();
            while !t.is_cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(100));
            std::fs::remove_file(&path).unwrap();
            Done::default()
        });
        while !half.exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        w.app.stop_work();
        assert!(!half.exists() && w.app.chores.is_empty());
    }

    #[test]
    fn lo_que_se_lee() {
        let waker: Waker = std::sync::Arc::new(|| {});
        let mut l = Load::new(&waker, |_| 7);
        while l.get().is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(l.get(), Some(&mut 7));
        // Soltarlo lo para.
        let (tx, rx) = crossbeam_channel::bounded(1);
        let l = Load::new(&waker, move |t| {
            while !t.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = tx.send(());
        });
        drop(l);
        assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok());
    }
}
