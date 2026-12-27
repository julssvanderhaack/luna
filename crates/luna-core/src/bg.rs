//! Grupos de hilos con tamaño fijo (HIL-02, MOD-07, MOD-14).

use crossbeam_channel::{unbounded, Receiver, Sender};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send + 'static>;

/// Grupo de hilos. Al soltarlo se vacía la cola y se espera a lo que está en marcha.
pub struct Pool {
    tx: Option<Sender<Job>>,
    rx: Receiver<Job>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    /// `low_priority` baja la prioridad de los hilos (miniaturas, conteos…).
    pub fn new(name: &str, size: usize, low_priority: bool, com: bool) -> Pool {
        let (tx, rx) = unbounded::<Job>();
        let threads = (0..size.max(1))
            .map(|i| {
                let rx = rx.clone();
                std::thread::Builder::new()
                    .name(format!("{name}-{i}"))
                    .spawn(move || {
                        if low_priority {
                            luna_platform::lower_thread_priority();
                        }
                        let _com = com.then(luna_platform::ComGuard::new);
                        while let Ok(job) = rx.recv() {
                            // Que uno falle no deja al grupo con un hilo menos.
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                        }
                    })
                    .expect("no se pudo crear un hilo")
            })
            .collect();
        Pool { tx: Some(tx), rx, threads }
    }

    pub fn spawn(&self, f: impl FnOnce() + Send + 'static) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Box::new(f));
        }
    }

    /// Trabajos pendientes en la cola.
    pub fn pending(&self) -> usize {
        self.rx.len()
    }
}

/// Espera a que acaben esos hilos, pero no más de `limit`; dice si han acabado todos. Los que
/// no (una unidad de red que no contesta, una miniatura que no sale) se dejan: al cerrar, el
/// sistema los corta.
pub fn join_within(threads: &mut Vec<JoinHandle<()>>, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while threads.iter().any(|t| !t.is_finished()) {
        if Instant::now() >= end {
            threads.clear();
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    for t in threads.drain(..) {
        let _ = t.join();
    }
    true
}

impl Drop for Pool {
    fn drop(&mut self) {
        // ROB-02: vaciar la cola y esperar.
        while self.rx.try_recv().is_ok() {}
        self.tx.take();
        join_within(&mut self.threads, Duration::from_secs(2));
    }
}

/// Número de generación (GEN-03): cada petición nueva invalida las anteriores.
#[derive(Clone, Default)]
pub struct Generation(Arc<AtomicU64>);

impl Generation {
    pub fn bump(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    pub fn is_current(&self, g: u64) -> bool {
        self.get() == g
    }
}

/// Marca de cancelación compartida (HIL-03).
#[derive(Clone, Default)]
pub struct Cancel(Arc<std::sync::atomic::AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Avisa a la interfaz de que hay algo nuevo (p. ej. `ctx.request_repaint`).
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Archivo en curso, con su destino final aunque la copia use un nombre temporal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferFile {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub moving: bool,
}

/// Una tarea larga: si hay que pararla, y cuánto lleva hecho de cuánto (0 = aún no se sabe).
#[derive(Clone, Default)]
pub struct Task {
    pub cancel: Cancel,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    transfer: Arc<Mutex<Option<Arc<TransferFile>>>>,
}

impl Task {
    pub fn set_transfer(&self, file: TransferFile) {
        *self.transfer.lock().unwrap() = Some(Arc::new(file));
    }

    pub fn transfer(&self) -> Option<Arc<TransferFile>> {
        self.transfer.lock().unwrap().clone()
    }


    /// Otra que se para con esta, con su propia cuenta.
    pub fn child(&self) -> Task {
        Task { cancel: self.cancel.clone(), ..Default::default() }
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
    /// Empieza a contar hasta `total`.
    pub fn set_total(&self, total: u64) {
        self.done.store(0, Ordering::SeqCst);
        self.total.store(total, Ordering::SeqCst);
    }
    pub fn set_done(&self, done: u64) {
        self.done.store(done, Ordering::SeqCst);
    }
    pub fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::SeqCst);
    }
    /// Lo hecho y el total.
    pub fn progress(&self) -> (u64, u64) {
        (self.done.load(Ordering::SeqCst), self.total.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cerrar no espera sin fin a un hilo atascado.
    #[test]
    fn no_espera_para_siempre() {
        let (tx, rx) = unbounded::<()>();
        let stuck = || {
            let rx = rx.clone();
            std::thread::spawn(move || {
                let _ = rx.recv();
            })
        };
        let start = Instant::now();
        assert!(!join_within(&mut vec![stuck(), std::thread::spawn(|| {})], Duration::from_millis(60)));
        let waited = start.elapsed();
        assert!(waited >= Duration::from_millis(60) && waited < Duration::from_secs(5), "{waited:?}");
        // Y si acaban, no espera de más.
        let mut all = vec![stuck()];
        drop(tx);
        assert!(join_within(&mut all, Duration::from_secs(20)) && all.is_empty());
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
