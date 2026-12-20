//! Lo que pasa sin que nadie toque nada, con la ventana entera: la caducidad de la papelera
//! (L14), los avisos de Windows y el reposo (L16). La papelera de verdad no se toca: en las
//! pruebas solo se apunta con qué plazo se habría limpiado.

use crate::app::{Dialog, Msg};
use crate::keys_tests::Win;
use luna_platform::SystemChange;
use std::time::{Duration, Instant};

/// Fotogramas durante un rato, para lo que no debe pasar.
fn a_while(w: &mut Win) {
    for _ in 0..10 {
        w.send(vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn ran(w: &Win) -> Vec<i64> {
    w.app.expired.lock().unwrap().clone()
}

/// L14: el plazo se aplica con Luna abierta, sin entrar en la papelera.
#[test]
fn el_plazo_de_la_papelera_se_aplica_sin_entrar_en_ella() {
    let mut w = Win::new(&["informe.txt"]);
    a_while(&mut w);
    assert!(ran(&w).is_empty(), "de serie, nunca");
    let expect = |w: &mut Win, days: &[i64]| {
        let start = Instant::now();
        while ran(w) != days {
            assert!(start.elapsed() < Duration::from_secs(10), "{:?}, y se esperaba {days:?}", ran(w));
            w.send(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // Elegido en Ajustes: al cerrar la ventana, por si se ha pinchado uno sin querer.
    w.app.dialog = Some(Dialog::Settings);
    w.app.s.trash_days = 7;
    a_while(&mut w);
    assert!(ran(&w).is_empty(), "aún se puede cambiar de idea");
    w.app.s.trash_days = 30;
    w.app.dialog = None;
    expect(&mut w, &[30]);
    // Quitarlo vale en el acto, y ya no se limpia más.
    w.app.dialog = Some(Dialog::Settings);
    w.app.s.trash_days = 0;
    a_while(&mut w);
    w.app.dialog = None;
    a_while(&mut w);
    assert_eq!(ran(&w), [30]);
    w.app.s.trash_days = 60;
    expect(&mut w, &[30, 60]);
}

/// L16: lo del sistema se vuelve a mirar cuando Windows avisa.
#[test]
fn los_avisos_de_windows() {
    let mut w = Win::new(&["informe.txt"]);
    let real = w.app.look;
    w.app.look.dark = !real.dark;
    w.app.drives.clear();
    a_while(&mut w);
    assert!(w.app.drives.is_empty() && w.app.look != real, "sin aviso no se pregunta");
    for change in [SystemChange::Look, SystemChange::Drives] {
        w.app.tx.send(Msg::System(change)).unwrap();
    }
    let start = Instant::now();
    w.until("el aspecto y las unidades", |a| a.look == real && !a.drives.is_empty());
    assert!(start.elapsed() >= Duration::from_millis(250), "sin esperar a que se asiente");
}

/// L16: sin nada en marcha, Luna no vuelve a pintarse sola.
#[test]
fn en_reposo_no_se_repinta() {
    let mut w = Win::new(&["informe.txt", "fotos/"]);
    let start = Instant::now();
    while w.repaint_in < Duration::from_secs(3600) {
        assert!(start.elapsed() < Duration::from_secs(20), "sigue pidiendo pintarse cada {:?}", w.repaint_in);
        w.send(vec![]);
        std::thread::sleep(Duration::from_millis(20));
    }
}
