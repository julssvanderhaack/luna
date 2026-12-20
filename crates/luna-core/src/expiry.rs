//! La caducidad de la papelera con la aplicación abierta (L14): al empezar, cada pocas horas y al
//! cambiar el plazo. Va en su propio hilo, así que no depende de que la ventana se pinte.

use crossbeam_channel::{RecvTimeoutError, Sender};
use std::time::Duration;

/// Cada cuánto se vuelve a mirar (como en Cid y en la de C++).
pub const EVERY: Duration = Duration::from_secs(6 * 3600);

/// El hilo que vacía lo caducado. Al soltarlo, acaba.
pub struct Expiry {
    tx: Sender<i64>,
}

impl Expiry {
    /// `days`: el plazo de ahora (0: nunca). `saved`: el que haya en los ajustes, que puede
    /// haberlo cambiado otra ventana. `run`: elimina lo que lleve más de ese plazo.
    pub fn start(days: i64, every: Duration, saved: impl Fn() -> i64 + Send + 'static, run: impl Fn(i64) + Send + 'static) -> Expiry {
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            let mut own = days;
            let mut now = days;
            loop {
                if now > 0 {
                    run(now);
                }
                match rx.recv_timeout(every) {
                    Ok(days) => (own, now) = (days, days),
                    // Lo borrado no vuelve: si aquí o en los ajustes dice «nunca», nunca; y si
                    // dicen plazos distintos, el más largo.
                    Err(RecvTimeoutError::Timeout) => {
                        let saved = saved();
                        now = if own <= 0 || saved <= 0 { 0 } else { own.max(saved) };
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Expiry { tx }
    }

    /// Se ha elegido otro plazo: se aplica ya.
    pub fn set(&self, days: i64) {
        let _ = self.tx.send(days);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::Arc;

    const SOON: Duration = Duration::from_millis(25);
    const LONG: Duration = Duration::from_secs(5);

    /// Con un reloj de juguete y sin tocar ninguna papelera: solo se apunta lo que se pediría.
    #[test]
    fn se_repite_y_quitar_el_plazo_la_para() {
        let (tx, ran) = crossbeam_channel::unbounded();
        let saved = Arc::new(AtomicI64::new(30));
        let read = saved.clone();
        let e = Expiry::start(30, SOON, move || read.load(Ordering::SeqCst), move |d| {
            let _ = tx.send(d);
        });
        // Al empezar y luego cada tanto.
        for _ in 0..3 {
            assert_eq!(ran.recv_timeout(LONG), Ok(30));
        }
        // Otro plazo, en el acto; al repetir, el más largo de los dos.
        saved.store(7, Ordering::SeqCst);
        e.set(7);
        while ran.recv_timeout(LONG).unwrap() != 7 {}
        saved.store(90, Ordering::SeqCst);
        while ran.recv_timeout(LONG).unwrap() != 90 {}
        // «Nunca» en los ajustes (quizá desde otra ventana) la para.
        saved.store(0, Ordering::SeqCst);
        std::thread::sleep(SOON * 4);
        while ran.try_recv().is_ok() {}
        assert!(ran.recv_timeout(SOON * 6).is_err(), "sigue limpiando");
        // Y «nunca» aquí también, aunque en los ajustes quede un plazo.
        e.set(0);
        saved.store(30, Ordering::SeqCst);
        std::thread::sleep(SOON * 4);
        while ran.try_recv().is_ok() {}
        assert!(ran.recv_timeout(SOON * 6).is_err(), "sigue limpiando");
    }

    #[test]
    fn sin_plazo_no_hace_nada() {
        let (tx, ran) = crossbeam_channel::unbounded();
        let e = Expiry::start(0, SOON, || 30, move |d| {
            let _ = tx.send(d);
        });
        assert!(ran.recv_timeout(SOON * 6).is_err());
        e.set(60);
        assert_eq!(ran.recv_timeout(LONG), Ok(60));
    }
}
