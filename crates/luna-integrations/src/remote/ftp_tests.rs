//! El cliente FTP contra un servidor de prueba en este mismo proceso, que escucha solo en
//! 127.0.0.1 y sirve una carpeta temporal.

use super::transfer::{remove_tree, Store, Transfer};
use super::*;
use luna_core::bg::Task;
use luna_core::ops::Answer;
use luna_core::remote::{Protocol, Server};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

/// `mlsd`: si sabe listar para programas; sin ello, solo `LIST`, como vsftpd.
fn serve(root: PathBuf, mlsd: bool) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for control in listener.incoming().flatten() {
            let root = root.clone();
            std::thread::spawn(move || session(control, &root, mlsd));
        }
    });
    port
}

fn on_disk(root: &Path, path: &str) -> PathBuf {
    root.join(path.trim_matches('/'))
}

fn facts(meta: &fs::Metadata) -> String {
    let kind = if meta.is_dir() { "dir" } else { "file" };
    format!("type={kind};size={};modify=20261219101112;", meta.len())
}

fn unix(meta: &fs::Metadata, name: &str) -> String {
    let kind = if meta.is_dir() { 'd' } else { '-' };
    format!("{kind}rw-r--r--    1 1000     1000     {:>8} Jan 05  2024 {name}", meta.len())
}

fn session(control: TcpStream, root: &Path, mlsd: bool) {
    let mut lines = BufReader::new(control.try_clone().unwrap());
    let mut out = control;
    let mut say = move |text: &str| {
        let _ = out.write_all(format!("{text}\r\n").as_bytes());
    };
    say("220 prueba");
    let (mut data, mut cwd, mut from, mut user) = (None::<TcpListener>, "/".to_owned(), String::new(), String::new());
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let (command, arg) = line.split_once(' ').unwrap_or((line, ""));
        let full = if arg.starts_with('/') { arg.to_owned() } else { format!("{}/{arg}", cwd.trim_end_matches('/')) };
        let path = on_disk(root, &full);
        let ok = |r: std::io::Result<()>| if r.is_ok() { "250 hecho" } else { "550 no se puede" };
        match command {
            "USER" => {
                user = arg.to_owned();
                say("331 la contraseña");
            }
            "PASS" => say(if user == "anonymous" || arg == "clave" { "230 dentro" } else { "530 no" }),
            "FEAT" if mlsd => say("211-Features:\r\n MLST type*;size*;modify*;\r\n UTF8\r\n211 End"),
            "FEAT" => say("211-Features:\r\n SIZE\r\n211 End"),
            "OPTS" | "TYPE" | "NOOP" => say("200 vale"),
            "PWD" => say(&format!("257 \"{cwd}\"")),
            "CWD" if path.is_dir() => {
                cwd = full;
                say("250 aquí");
            }
            "CWD" => say("550 no es una carpeta"),
            "PASV" => {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let port = listener.local_addr().unwrap().port();
                data = Some(listener);
                // Una dirección que no es la suya: el cliente tiene que usar la del control.
                say(&format!("227 Entering Passive Mode (10,0,0,1,{},{})", port / 256, port % 256));
            }
            "LIST" | "MLSD" => {
                let Some(listener) = data.take() else { continue };
                let dir = if command == "MLSD" { path } else { on_disk(root, &cwd) };
                let Ok(found) = fs::read_dir(&dir) else {
                    say("550 no está");
                    continue;
                };
                say("150 va");
                let (mut socket, _) = listener.accept().unwrap();
                for item in found.flatten() {
                    let (name, meta) = (item.file_name().to_string_lossy().into_owned(), item.metadata().unwrap());
                    let row = if command == "MLSD" { format!("{} {name}", facts(&meta)) } else { unix(&meta, &name) };
                    let _ = socket.write_all(format!("{row}\r\n").as_bytes());
                }
                drop(socket);
                say("226 listo");
            }
            "MLST" => match fs::metadata(&path) {
                Ok(meta) => say(&format!("250-Inicio\r\n {} {full}\r\n250 Fin", facts(&meta))),
                Err(_) => say("550 no está"),
            },
            "RETR" => {
                let Some(listener) = data.take() else { continue };
                let Ok(bytes) = fs::read(&path) else {
                    say("550 no está");
                    continue;
                };
                say("150 va");
                let (mut socket, _) = listener.accept().unwrap();
                let sent = socket.write_all(&bytes);
                drop(socket);
                say(if sent.is_ok() { "226 listo" } else { "426 cortado" });
            }
            "STOR" => {
                let Some(listener) = data.take() else { continue };
                let Ok(mut file) = fs::File::create(&path) else {
                    say("553 no se puede");
                    continue;
                };
                say("150 venga");
                let (mut socket, _) = listener.accept().unwrap();
                let _ = std::io::copy(&mut socket, &mut file);
                drop(file);
                say("226 listo");
            }
            "DELE" => say(ok(fs::remove_file(&path))),
            "RMD" => say(ok(fs::remove_dir(&path))),
            "MKD" => say(if fs::create_dir(&path).is_ok() { "257 hecha" } else { "550 no se puede" }),
            "RNFR" if path.exists() => {
                from = full;
                say("350 ¿a qué?");
            }
            "RNFR" => say("550 no está"),
            "RNTO" => say(ok(fs::rename(on_disk(root, &from), &path))),
            "QUIT" => {
                say("221 adiós");
                return;
            }
            _ => say("502 no sé"),
        }
    }
}

fn server(user: &str, port: u16) -> Server {
    Server::new(Protocol::Ftp, user, "127.0.0.1", Some(port)).unwrap()
}

fn login(port: u16) -> Box<dyn RemoteFs> {
    connect(&server("ana", port), Login { ask: Box::new(|_| Some("clave".into())), askpass_program: PathBuf::new(), ssh_args: Vec::new() }).unwrap()
}

fn noise(len: u32) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8).collect()
}

fn names(fs: &mut dyn RemoteFs, dir: &str) -> Vec<(String, bool)> {
    let mut all: Vec<(String, bool)> = fs.list(dir).unwrap().into_iter().map(|e| (e.name, e.is_dir)).collect();
    all.sort();
    all
}

#[test]
fn entrar_con_contrasena_anonimo_o_nada() {
    let tmp = tempfile::tempdir().unwrap();
    let port = serve(tmp.path().to_path_buf(), true);
    let with = |user: &str, answer: Option<&'static str>| {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let log = asked.clone();
        let ask: Ask = Box::new(move |p| {
            log.lock().unwrap().push(p.to_owned());
            answer.map(str::to_owned)
        });
        let got = connect(&server(user, port), Login { ask, askpass_program: PathBuf::new(), ssh_args: Vec::new() }).map(drop);
        let asked = asked.lock().unwrap().clone();
        (got, asked)
    };
    assert_eq!(with("", None), (Ok(()), vec![]));
    let (got, asked) = with("ana", Some("clave"));
    assert_eq!(got, Ok(()));
    assert_eq!(asked, [format!("ana@127.0.0.1:{port}'s password:")]);
    assert_eq!(with("ana", Some("otra")).0, Err(ConnectError::Auth));
    assert_eq!(with("ana", None).0, Err(ConnectError::Cancelled));
    // Si se pide FTPS y el servidor no cifra, no se sigue sin cifrar.
    let secure = Server { protocol: Protocol::Ftps, ..server("", port) };
    let ask: Ask = Box::new(|_| panic!("no se pregunta nada"));
    assert_eq!(connect(&secure, Login { ask, askpass_program: PathBuf::new(), ssh_args: Vec::new() }).map(drop), Err(ConnectError::NoTls));
}

#[test]
fn listar_subir_bajar_y_cambiar() {
    for mlsd in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("una carpeta")).unwrap();
        fs::write(tmp.path().join("a ñ.txt"), "hola").unwrap();
        let port = serve(tmp.path().to_path_buf(), mlsd);
        let mut s = login(port);
        assert_eq!(s.home().unwrap(), "/");
        assert_eq!(names(&mut *s, "/"), [("a ñ.txt".to_owned(), false), ("una carpeta".to_owned(), true)], "mlsd {mlsd}");
        let found = s.stat("/a ñ.txt").unwrap().unwrap();
        assert_eq!((found.name.as_str(), found.size, found.is_dir), ("a ñ.txt", 4, false));
        assert!(found.mtime > 0);
        assert!(s.stat("/no").unwrap().is_none() && s.stat("/no/está").unwrap().is_none());
        assert!(s.stat("/").unwrap().unwrap().is_dir);
        assert!(s.alive(), "no estar no es un fallo de la conexión");

        let data = noise(1_000_003);
        let mut counted = 0;
        s.upload(&mut &data[..], "/grande.bin", &mut |n| {
            counted += n;
            true
        })
        .unwrap();
        assert_eq!(counted, data.len() as u64);
        assert!(fs::read(tmp.path().join("grande.bin")).unwrap() == data);
        let mut back = Vec::new();
        s.download("/grande.bin", &mut back, &mut |_| true).unwrap();
        assert!(back == data, "{} bytes", back.len());

        // Dejar una subida a medias no estropea la sesión.
        let cut = s.upload(&mut &data[..], "/cortado", &mut |_| false);
        assert_eq!(cut.unwrap_err().kind(), ErrorKind::Interrupted);
        assert!(s.alive());
        s.remove_file("/cortado").unwrap();
        // Una bajada a medias sí: se entra otra vez.
        let cut = s.download("/grande.bin", &mut Vec::new(), &mut |_| false);
        assert_eq!(cut.unwrap_err().kind(), ErrorKind::Interrupted);
        assert!(!s.alive());
        let mut s = login(port);

        s.mkdir("/nueva").unwrap();
        s.create("/nueva/vacio").unwrap();
        assert_eq!(s.create("/nueva/vacio").unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert_eq!(s.rename("/a ñ.txt", "/grande.bin").unwrap_err().kind(), ErrorKind::AlreadyExists);
        s.rename("/a ñ.txt", "/nueva/b.txt").unwrap();
        s.replace("/nueva/b.txt", "/grande.bin").unwrap();
        assert_eq!(fs::read_to_string(tmp.path().join("grande.bin")).unwrap(), "hola");
        assert!(s.remove_file("/nada").is_err() && s.alive());
        assert!(s.mkdir("/a\r\nDELE /grande.bin").is_err());
        assert!(tmp.path().join("grande.bin").exists());
        remove_tree(&mut *s, "/nueva", &Task::default()).unwrap();
        assert!(!tmp.path().join("nueva").exists());
    }
}

#[test]
fn copiar_carpetas_con_un_servidor_ftp() {
    let remote = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let source = local.path().join("fotos");
    fs::create_dir_all(source.join("viaje")).unwrap();
    fs::write(source.join("viaje/una.jpg"), noise(70_000)).unwrap();
    fs::write(source.join("notas.txt"), "nuevas").unwrap();
    fs::create_dir(remote.path().join("fotos")).unwrap();
    fs::write(remote.path().join("fotos/notas.txt"), "viejas").unwrap();
    let port = serve(remote.path().to_path_buf(), true);
    let mut s = login(port);
    let task = Task::default();
    let temp = local.path().join("paso");
    let mut ask = |_: &str, _: &RemoteEntry, _: &RemoteEntry| Answer::Replace;
    let mut work = Transfer { from: Store::Local, to: Store::Remote(&mut *s), cut: false, task: &task, ask: &mut ask, temp: temp.clone(), problems: Vec::new(), made: Vec::new() };
    work.run(&[source.to_string_lossy().into_owned()], "/");
    assert!(work.problems.is_empty(), "{:?}", work.problems);
    assert_eq!(fs::read_to_string(remote.path().join("fotos/notas.txt")).unwrap(), "nuevas");
    assert!(fs::read(remote.path().join("fotos/viaje/una.jpg")).unwrap() == noise(70_000));

    // Y de vuelta, moviendo: allí no queda nada.
    let back = local.path().join("vuelta");
    fs::create_dir(&back).unwrap();
    let mut work = Transfer { from: Store::Remote(&mut *s), to: Store::Local, cut: true, task: &task, ask: &mut ask, temp, problems: Vec::new(), made: Vec::new() };
    let mut files = Vec::new();
    work.run_with_paths(&["/fotos".to_owned()], &back.to_string_lossy(), &mut |src, dst| files.push((src.to_owned(), PathBuf::from(dst))));
    assert!(files.contains(&("/fotos/viaje/una.jpg".to_owned(), back.join("fotos/viaje/una.jpg"))));
    assert_eq!(task.progress(), (70_006, 70_006));
    assert!(work.problems.is_empty(), "{:?}", work.problems);
    assert!(fs::read(back.join("fotos/viaje/una.jpg")).unwrap() == noise(70_000));
    assert!(!remote.path().join("fotos").exists());
}
