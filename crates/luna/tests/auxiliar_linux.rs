//! El auxiliar de administrador (L20) de verdad, en Linux: se lanza `luna` y se habla con él por
//! la tubería, sin pedir permiso (el arranque directo equivale al «open» de Windows).

#![cfg(target_os = "linux")]

use std::path::Path;

fn hex(p: &Path) -> String {
    p.to_string_lossy().encode_utf16().map(|c| format!("{c:04x}")).collect()
}

fn ask(request: &str, cancelled: bool) -> Vec<String> {
    let exe = Path::new(env!("CARGO_BIN_EXE_luna"));
    let mut lines = Vec::new();
    luna_platform::talk_helper(exe, &["--admin-helper".into()], "open", request, &|| cancelled, &mut |l| lines.push(l.to_string())).unwrap();
    lines
}

#[test]
fn lee_y_hace_por_la_tuberia() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("carpeta ñ Ω");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "hola").unwrap();

    let lines = ask(&format!("lang es\nuser nadie\nwhat list\ndir {}\nend\n", hex(&dir)), false);
    assert_eq!(lines.first().unwrap(), &format!("listed {}", hex(&dir)), "{lines:?}");
    assert!(lines[1].starts_with(&format!("entry {} 4 ", hex(Path::new("a.txt")))), "{lines:?}");
    assert_eq!(lines.last().unwrap(), "done");

    let new = dir.join("nueva");
    let lines = ask(&format!("lang es\nuser nadie\nwhat create\nitem {} 1\nend\n", hex(&new)), false);
    assert!(new.is_dir() && lines.iter().any(|l| l == &format!("pair  {}", hex(&new))), "{lines:?}");
    assert_eq!(lines.last().unwrap(), "done");

    // La papelera de otro usuario no se toca.
    let file = dir.join("a.txt");
    let lines = ask(&format!("lang es\nuser nadie\nwhat trash\nitem {} \nend\n", hex(&file)), false);
    assert!(file.exists() && lines.iter().any(|l| l.starts_with("error ")), "{lines:?}");
}

/// Si el auxiliar no llega a conectar, no se queda esperando.
#[test]
fn uno_que_se_va_sin_contestar() {
    let exe = Path::new(env!("CARGO_BIN_EXE_luna"));
    let r = luna_platform::talk_helper(exe, &["--version".into()], "open", "end\n", &|| false, &mut |_| {});
    assert!(matches!(r, Err(luna_platform::ElevateError::Other(_))), "{r:?}");
}
