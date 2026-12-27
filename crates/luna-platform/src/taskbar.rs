//! El progreso en el icono de la barra de tareas (WIN32-30), que lo pinta otro programa y puede
//! tardar en contestar, sobre todo con el disco ocupado: justo cuando hay progreso que enseñar.
//! Por eso habla con él un hilo aparte: la ventana le dice por dónde va y sigue con lo suyo.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

/// El tanto por ciento hecho; nada, si no hay nada en marcha.
pub(crate) type Percent = Option<u8>;

/// Lo que se deja entre un aviso y el siguiente: con muchos seguidos, la barra se atasca.
const PACE: Duration = Duration::from_millis(250);
/// Las veces que se intenta cada uno: el botón de la ventana puede no estar aún.
const TRIES: usize = 20;

pub(crate) struct Taskbar<P> {
    /// Lo que pinta el icono, y dice si ha podido. Se lo queda el hilo, que empieza al haber progreso.
    paint: Option<P>,
    painter: Option<Sender<Percent>>,
    /// Lo último que se le ha dicho.
    told: Percent,
}

impl<P: FnMut(Percent) -> bool + Send + 'static> Taskbar<P> {
    pub const fn new(paint: P) -> Self {
        Taskbar { paint: Some(paint), painter: None, told: None }
    }

    /// Por dónde va, de 0 a 1. No espera a nadie, y repetir lo mismo no cuesta nada.
    pub fn show(&mut self, fraction: Option<f32>) {
        let percent = fraction.map(|f| (f.clamp(0.0, 1.0) * 100.0) as u8);
        if percent == self.told {
            return;
        }
        self.told = percent;
        if let Some(paint) = self.paint.take() {
            let (tx, rx) = channel();
            let thread = std::thread::Builder::new().name("barra-de-tareas".into());
            self.painter = thread.spawn(move || paint_all(&rx, PACE, paint)).is_ok().then_some(tx);
        }
        if let Some(painter) = &self.painter {
            let _ = painter.send(percent);
        }
    }
}

/// Pinta lo que se va diciendo; de lo que llega mientras tanto, solo lo último.
fn paint_all(told: &Receiver<Percent>, pace: Duration, mut paint: impl FnMut(Percent) -> bool) {
    while let Ok(mut percent) = told.recv() {
        for _ in 0..TRIES {
            percent = told.try_iter().last().unwrap_or(percent);
            let painted = paint(percent);
            std::thread::sleep(pace);
            if painted {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Con la barra atascada la ventana sigue, y al soltarse se pinta lo último: que ya ha acabado.
    #[test]
    fn la_ventana_no_espera_a_la_barra() {
        let ((painted, seen), (free, stuck)) = (channel(), channel::<()>());
        let limit = Duration::from_secs(20);
        let mut bar = Taskbar::new(move |p| {
            painted.send(p).unwrap();
            stuck.recv_timeout(limit).is_ok()
        });
        bar.show(Some(0.0));
        assert_eq!(seen.recv_timeout(limit), Ok(Some(0)));
        let start = Instant::now();
        (1..=100).for_each(|i| bar.show(Some(i as f32 / 100.0)));
        bar.show(None);
        assert!(start.elapsed() < limit / 2, "{:?}", start.elapsed());
        free.send(()).unwrap();
        assert_eq!(seen.recv_timeout(limit), Ok(None));
        free.send(()).unwrap();
    }

    /// Un aviso por cada tanto por ciento, y no uno por fotograma; sin progreso, ni hilo.
    #[test]
    fn solo_se_dice_lo_que_cambia() {
        let mut bar = Taskbar::new(|_| true);
        bar.show(None);
        assert!(bar.painter.is_none() && bar.paint.is_some());
        let (tx, rx) = channel();
        let mut bar = Taskbar { paint: None::<fn(Percent) -> bool>, painter: Some(tx), told: None };
        (0..=5000).for_each(|i| bar.show(Some(i as f32 / 5000.0)));
        assert!(rx.try_iter().eq((0..=100).map(Some)));
        bar.show(Some(1.5));
        assert_eq!(rx.try_iter().count(), 0);
        bar.show(None);
        bar.show(None);
        assert!(rx.try_iter().eq([None]));
    }

    #[test]
    fn se_insiste_hasta_que_hay_boton() {
        let paint_until = |ready: usize| {
            let (tx, rx) = channel();
            tx.send(Some(7)).unwrap();
            drop(tx);
            let mut seen = Vec::new();
            paint_all(&rx, Duration::ZERO, |p| {
                seen.push(p);
                seen.len() == ready
            });
            seen
        };
        assert_eq!(paint_until(1), [Some(7)]);
        assert_eq!(paint_until(3), [Some(7); 3]);
        // Si no aparece, se deja: ya vendrá el siguiente aviso.
        assert_eq!(paint_until(usize::MAX), [Some(7); TRIES]);
    }

    #[test]
    fn descansa_entre_aviso_y_aviso() {
        let pace = Duration::from_millis(30);
        let (tx, rx) = channel();
        let mut tx = Some(tx);
        tx.as_ref().unwrap().send(Some(0)).unwrap();
        let mut at = Vec::new();
        paint_all(&rx, pace, |p| {
            at.push(Instant::now());
            match p {
                Some(4) => tx = None,
                p => tx.as_ref().unwrap().send(p.map(|n| n + 1)).unwrap(),
            }
            true
        });
        assert_eq!(at.len(), 5);
        // Con margen: hay relojes que despiertan un poco antes.
        assert!(at.windows(2).all(|w| w[1] - w[0] > pace / 2), "{at:?}");
    }
}
