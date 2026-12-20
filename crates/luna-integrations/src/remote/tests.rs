//! El cliente SFTP contra el `sftp-server` que trae Git, hablando por tuberías: el mismo
//! protocolo que va por dentro de `ssh`, sin red.

use super::sftp::Sftp;
use super::*;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Child, Command, Stdio};

const SERVER: &str = r"C:\Program Files\Git\usr\lib\ssh\sftp-server.exe";

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn local_session(dir: &Path) -> Option<Sftp> {
    if !Path::new(SERVER).is_file() {
        eprintln!("No está {SERVER}: no se prueba.");
        return None;
    }
    let path = format!(r"C:\Program Files\Git\usr\bin;{}", std::env::var("PATH").unwrap_or_default());
    let mut child = Command::new(SERVER).current_dir(dir).env("PATH", path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (input, output) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    Some(Sftp::new(Box::new(input), Box::new(output), Some(Box::new(Process(child)))).unwrap())
}

/// Tres megas que no se repiten: un trozo fuera de sitio se notaría.
fn noise(len: u32) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8).collect()
}

#[test]
fn subir_y_bajar_da_lo_mismo_y_se_puede_dejar_a_medias() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut s) = local_session(tmp.path()) else { return };
    let home = s.home().unwrap();
    assert!(home.starts_with('/'), "{home}");
    let file = format!("{home}/grande ñ 100%.bin");
    let data = noise(3_000_017);
    let mut counted = 0;
    s.upload(&mut &data[..], &file, &mut |n| {
        counted += n;
        true
    })
    .unwrap();
    assert_eq!(counted, data.len() as u64);
    assert!(fs::read(tmp.path().join("grande ñ 100%.bin")).unwrap() == data);
    let mut back = Vec::new();
    s.download(&file, &mut back, &mut |_| true).unwrap();
    assert!(back == data, "{} bytes", back.len());

    let mut got = 0;
    let stopped = s.download(&file, &mut Vec::new(), &mut |n| {
        got += n;
        got < 100_000
    });
    assert_eq!(stopped.unwrap_err().kind(), ErrorKind::Interrupted);
    let cut = s.upload(&mut &data[..], &format!("{home}/cortado"), &mut |_| false);
    assert_eq!(cut.unwrap_err().kind(), ErrorKind::Interrupted);
    // La sesión sigue sirviendo después de dejar algo a medias.
    s.upload(&mut &b""[..], &format!("{home}/vacio"), &mut |_| true).unwrap();
    let mut empty = Vec::new();
    s.download(&format!("{home}/vacio"), &mut empty, &mut |_| true).unwrap();
    assert!(empty.is_empty() && s.alive());
}

#[test]
fn carpetas_nombres_y_borrados() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("a.txt"), "hola").unwrap();
    let Some(mut s) = local_session(tmp.path()) else { return };
    let home = s.home().unwrap();
    let at = |name: &str| format!("{home}/{name}");

    s.mkdir(&at("carpeta")).unwrap();
    s.create(&at("carpeta/dentro")).unwrap();
    assert!(s.create(&at("carpeta/dentro")).is_err(), "no pisa");
    for i in 0..250 {
        fs::write(tmp.path().join("carpeta").join(format!("{i:03}")), "x").unwrap();
    }
    assert_eq!(s.list(&at("carpeta")).unwrap().len(), 251, "en varias tandas");

    let mut names: Vec<(String, bool)> = s.list(&home).unwrap().into_iter().map(|e| (e.name, e.is_dir)).collect();
    names.sort();
    assert_eq!(names, [("a.txt".to_owned(), false), ("carpeta".to_owned(), true)]);
    let a = s.stat(&at("a.txt")).unwrap().unwrap();
    assert!(a.size == 4 && a.mtime > 1_600_000_000 && !a.is_dir && !a.is_link);
    assert_eq!(s.stat(&at("no está")).unwrap(), None);
    assert_eq!(s.list(&at("no está")).unwrap_err().kind(), ErrorKind::NotFound);

    s.rename(&at("a.txt"), &at("b.txt")).unwrap();
    fs::write(tmp.path().join("c.txt"), "nuevo").unwrap();
    assert!(s.rename(&at("c.txt"), &at("b.txt")).is_err(), "no pisa");
    s.replace(&at("c.txt"), &at("b.txt")).unwrap();
    assert_eq!(fs::read_to_string(tmp.path().join("b.txt")).unwrap(), "nuevo");

    assert!(s.remove_dir(&at("carpeta")).is_err(), "no está vacía");
    for e in s.list(&at("carpeta")).unwrap() {
        s.remove_file(&at(&format!("carpeta/{}", e.name))).unwrap();
    }
    s.remove_dir(&at("carpeta")).unwrap();
    s.remove_file(&at("b.txt")).unwrap();
    assert!(s.list(&home).unwrap().is_empty());
}

#[test]
#[cfg(windows)]
fn un_nombre_del_servidor_no_puede_salirse_de_la_carpeta() {
    use super::transfer::local_name;
    for (server, local) in [
        (r"..\..\fuera", ".._.._fuera"),
        ("a:b?c*", "a_b_c_"),
        ("punto. . ", "punto"),
        ("..", "_"),
        ("NUL", "_NUL"),
        ("con.txt", "_con.txt"),
        ("normal ñ.txt", "normal ñ.txt"),
    ] {
        assert_eq!(local_name(server), local, "{server}");
    }
}

#[test]
fn copiar_y_mover_carpetas_preguntando_por_lo_que_ya_esta() {
    use super::transfer::{remove_tree, Store, Transfer, Why};
    use luna_core::bg::Task;
    use luna_core::ops::Answer;

    let server_dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let Some(mut s) = local_session(server_dir.path()) else { return };
    let home = s.home().unwrap();
    let text = |p: &Path| p.to_string_lossy().into_owned();
    let tree = local.path().join("árbol");
    fs::create_dir_all(tree.join("dentro")).unwrap();
    fs::write(tree.join("uno.txt"), "uno").unwrap();
    fs::write(tree.join("dentro/dos.bin"), noise(100_000)).unwrap();

    let task = Task::default();
    let mut asked = Vec::new();
    let mut answer = Answer::Cancel;
    let run = |s: &mut Sftp, up: bool, cut: bool, sources: &[String], dest: &str, answer: Answer, asked: &mut Vec<String>| {
        let mut ask = |name: &str, _: &RemoteEntry, _: &RemoteEntry| {
            asked.push(name.to_owned());
            answer
        };
        let (from, to): (Store, Store) = if up { (Store::Local, Store::Remote(s)) } else { (Store::Remote(s), Store::Local) };
        let mut t = Transfer { from, to, cut, task: &task, ask: &mut ask, temp: std::env::temp_dir(), problems: Vec::new(), made: Vec::new() };
        t.run(sources, dest);
        assert!(t.problems.iter().all(|p| !matches!(p.what, Why::Io(_) | Why::Size)), "{:?}", t.problems);
        t.made
    };

    // Subir: nada que preguntar, y sin restos.
    let made = run(&mut s, true, false, &[text(&tree)], &home, answer, &mut asked);
    assert_eq!(made, [format!("{home}/árbol")]);
    assert_eq!(task.progress(), (100_003, 100_003));
    assert!(asked.is_empty() && fs::read(server_dir.path().join("árbol/dentro/dos.bin")).unwrap() == noise(100_000));
    assert_eq!(fs::read_dir(server_dir.path().join("árbol")).unwrap().count(), 2);

    // Otra vez encima: las carpetas se juntan y se pregunta por cada archivo.
    fs::write(server_dir.path().join("árbol/uno.txt"), "el del servidor").unwrap();
    answer = Answer::Skip;
    let made = run(&mut s, true, true, &[text(&tree)], &home, answer, &mut asked);
    asked.sort();
    assert_eq!(asked, ["dos.bin", "uno.txt"]);
    // Se ha saltado todo: al mover, nada se borra del origen.
    assert!(made.is_empty() && tree.join("uno.txt").is_file() && tree.join("dentro/dos.bin").is_file());

    // Bajar conservando las dos.
    fs::write(local.path().join("uno.txt"), "el de aquí").unwrap();
    let made = run(&mut s, false, false, &[format!("{home}/árbol/uno.txt")], &text(local.path()), Answer::KeepBoth, &mut asked);
    assert_eq!(made.len(), 1);
    assert_ne!(made[0], text(&local.path().join("uno.txt")));
    assert_eq!(fs::read_to_string(&made[0]).unwrap(), "el del servidor");
    assert_eq!(fs::read_to_string(local.path().join("uno.txt")).unwrap(), "el de aquí");

    // Sustituir y mover: el origen desaparece al llegar entero.
    let made = run(&mut s, false, true, &[format!("{home}/árbol")], &text(local.path()), Answer::Replace, &mut asked);
    assert_eq!(made, [text(&tree)]);
    assert_eq!(fs::read_to_string(tree.join("uno.txt")).unwrap(), "el del servidor");
    assert!(!server_dir.path().join("árbol").exists());

    // Borrar del todo.
    run(&mut s, true, false, &[text(&tree)], &home, Answer::Replace, &mut asked);
    remove_tree(&mut s, &format!("{home}/árbol"), &task).unwrap();
    assert!(!server_dir.path().join("árbol").exists());
    assert!(remove_tree(&mut s, "/", &task).is_err(), "la raíz no");
}
