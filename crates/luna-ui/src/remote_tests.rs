//! Las carpetas de un servidor dentro de la ventana (L18), contra el `sftp-server` que trae
//! Git hablando por tuberías: el mismo protocolo que va por dentro de `ssh`, sin red.

use crate::app::Dialog;
use crate::gestures_tests::{drag, drop_at};
use crate::keys_tests::Win;
use egui::{Key, Modifiers};
use luna_core::remote::{Protocol, RemoteLocation, Server};
use luna_core::Location;
use luna_integrations::remote::sftp::Sftp;
use luna_integrations::remote::ssh::NoShell;
use luna_integrations::remote::{ConnectError, RemoteFs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

const SERVER: &str = r"C:\Program Files\Git\usr\lib\ssh\sftp-server.exe";

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn(dir: &Path) -> Result<Box<dyn RemoteFs>, ConnectError> {
    let path = format!(r"C:\Program Files\Git\usr\bin;{}", std::env::var("PATH").unwrap_or_default());
    let mut child = Command::new(SERVER).current_dir(dir).env("PATH", path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| ConnectError::Other(e.to_string()))?;
    let (input, output) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let fs = Sftp::new(Box::new(input), Box::new(output), Some(Box::new(Process(child)))).map_err(|e| ConnectError::Other(e.to_string()))?;
    Ok(Box::new(fs))
}

/// Luna con un «servidor»: la carpeta `servidor`, con esos archivos (con `/` al final,
/// carpetas), vista por SFTP. Sin Git no hay con qué probar.
pub fn server(files: &[&str]) -> Option<(Win, PathBuf)> {
    if !Path::new(SERVER).is_file() {
        eprintln!("No está {SERVER}: no se prueba.");
        return None;
    }
    let mut w = Win::new(&["local.txt", "fotos/"]);
    let dir = w.tmp.path().join("servidor");
    std::fs::create_dir_all(&dir).unwrap();
    for f in files {
        match f.strip_suffix('/') {
            Some(d) => std::fs::create_dir_all(dir.join(d)).unwrap(),
            None => std::fs::write(dir.join(f), format!("contenido de {f}")).unwrap(),
        }
    }
    let start = dir.clone();
    w.app.servers.connector = Arc::new(move |_, _| spawn(&start));
    // Sin `ssh` de verdad: el de prueba sí da un intérprete.
    w.app.servers.checker = Arc::new(|_, _, _| Ok(()));
    Some((w, dir))
}

pub fn address() -> RemoteLocation {
    RemoteLocation::new(Server::new(Protocol::Sftp, "prueba", "equipo", None).unwrap(), "")
}

/// Espera a que el panel enseñe la carpeta del servidor, ya listada.
pub fn listed(w: &mut Win, last: &str) {
    let last = last.to_owned();
    w.until("el listado del servidor", move |a| {
        let p = a.pane();
        matches!(&p.loc, Location::Remote(r) if !r.path.is_empty() && (last.is_empty() || r.name() == last)) && !p.loading && !p.dirty
    });
    w.send(vec![]);
}

pub fn connect(w: &mut Win) {
    w.app.connect_server(address(), false);
    listed(w, "");
}


fn select(w: &mut Win, name: &str) {
    w.pick(name);
    w.send(vec![]);
    assert_eq!(w.chosen(), [name]);
}

#[test]
fn se_entra_y_se_recorre() {
    let Some((mut w, _dir)) = server(&["docs/", "uno.txt", ".oculto"]) else { return };
    connect(&mut w);
    assert_eq!(w.names(), ["docs", "uno.txt"]);
    assert_eq!(w.app.servers.open(), [address().server]);
    // Está en la barra lateral.
    assert!(w.sees("prueba@equipo"));
    select(&mut w, "docs");
    w.press(Key::Enter, Modifiers::NONE);
    listed(&mut w, "docs");
    assert!(w.names().is_empty());
    w.press(Key::Backspace, Modifiers::NONE);
    w.until("volver arriba", |a| a.pane().entries.iter().any(|e| e.display == "uno.txt") && !a.pane().loading);
    // Desconectar vuelve a una carpeta del disco.
    w.app.server_command(&w.ctx.clone(), crate::servers::ServerCommand::Disconnect(address().server));
    w.send(vec![]);
    assert!(matches!(w.app.pane().loc, Location::Dir(_)));
    assert!(w.app.servers.open().is_empty());
}

#[test]
fn copiar_subir_bajar_y_mover() {
    let Some((mut w, dir)) = server(&["docs/", "arriba.txt"]) else { return };
    // Subir: copiar en el disco, pegar en el servidor.
    select(&mut w, "local.txt");
    w.press(Key::C, Modifiers::COMMAND);
    connect(&mut w);
    w.press(Key::V, Modifiers::COMMAND);
    w.finish();
    assert_eq!(std::fs::read_to_string(dir.join("local.txt")).unwrap(), "prueba");
    assert!(w.path("local.txt").exists());
    // Bajar: copiar en el servidor, pegar en el disco.
    w.until("lo subido", |a| a.pane().entries.iter().any(|e| e.display == "local.txt") && !a.pane().loading);
    select(&mut w, "arriba.txt");
    w.press(Key::C, Modifiers::COMMAND);
    let local = Location::Dir(w.path("fotos"));
    w.app.navigate(0, 0, local);
    w.finish();
    w.press(Key::V, Modifiers::COMMAND);
    w.finish();
    assert_eq!(std::fs::read_to_string(w.path("fotos/arriba.txt")).unwrap(), "contenido de arriba.txt");
    assert!(dir.join("arriba.txt").exists());
    // Mover dentro del servidor: cortar y pegar en otra carpeta.
    connect(&mut w);
    select(&mut w, "arriba.txt");
    w.press(Key::X, Modifiers::COMMAND);
    select(&mut w, "docs");
    w.press(Key::Enter, Modifiers::NONE);
    listed(&mut w, "docs");
    w.press(Key::V, Modifiers::COMMAND);
    w.finish();
    assert!(dir.join("docs/arriba.txt").exists() && !dir.join("arriba.txt").exists());
    w.until("lo movido", |a| a.pane().entries.iter().any(|e| e.display == "arriba.txt") && !a.pane().loading);
}

#[test]
fn renombrar_crear_y_borrar_preguntando() {
    let Some((mut w, dir)) = server(&["docs/", "viejo.txt"]) else { return };
    connect(&mut w);
    select(&mut w, "viejo.txt");
    w.press(Key::F2, Modifiers::NONE);
    w.press(Key::A, Modifiers::COMMAND);
    w.write("nuevo.txt");
    w.press(Key::Enter, Modifiers::NONE);
    w.finish();
    assert!(dir.join("nuevo.txt").exists() && !dir.join("viejo.txt").exists());
    w.until("lo renombrado", |a| a.pane().entries.iter().any(|e| e.display == "nuevo.txt") && !a.pane().loading);
    assert_eq!(w.chosen(), ["nuevo.txt"]);
    // Carpeta nueva, con el nombre puesto para cambiarlo.
    w.press(Key::N, Modifiers::COMMAND | Modifiers::SHIFT);
    w.finish();
    w.until("la carpeta nueva", |a| a.pane().entries.iter().any(|e| e.display == "Nueva carpeta") && !a.pane().loading);
    w.send(vec![]);
    w.press(Key::A, Modifiers::COMMAND);
    w.write("mas");
    w.press(Key::Enter, Modifiers::NONE);
    w.finish();
    w.until("con su nombre", |a| a.pane().entries.iter().any(|e| e.display == "mas") && !a.pane().loading);
    assert!(dir.join("mas").is_dir() && !dir.join("Nueva carpeta").exists());
    // Borrar: siempre se pregunta, y es para siempre.
    select(&mut w, "nuevo.txt");
    w.press(Key::Delete, Modifiers::NONE);
    assert!(matches!(w.app.dialog, Some(Dialog::Confirm { .. })));
    w.press(Key::Escape, Modifiers::NONE);
    assert!(w.app.dialog.is_none() && dir.join("nuevo.txt").exists());
    select(&mut w, "nuevo.txt");
    w.press(Key::Delete, Modifiers::SHIFT);
    w.pick("Eliminar");
    w.finish();
    assert!(!dir.join("nuevo.txt").exists());
    w.until("sin él", |a| !a.pane().entries.iter().any(|e| e.display == "nuevo.txt") && !a.pane().loading);
}

#[test]
fn abrir_baja_una_copia() {
    let Some((mut w, _dir)) = server(&["leeme.txt"]) else { return };
    connect(&mut w);
    select(&mut w, "leeme.txt");
    w.press(Key::Enter, Modifiers::NONE);
    let status = w.finish();
    assert_eq!(status, "Abierta una copia: los cambios no se suben solos.");
}

#[test]
fn chocar_al_copiar_pregunta() {
    let Some((mut w, dir)) = server(&["local.txt"]) else { return };
    let source = w.path("local.txt");
    connect(&mut w);
    let here = match &w.app.pane().loc {
        Location::Remote(r) => r.to_path(),
        other => panic!("no es un servidor: {other:?}"),
    };
    w.app.transfer_remote(vec![source], here, false);
    w.until("la pregunta", |a| !a.conflicts.is_empty());
    w.pick("Reemplazar");
    w.finish();
    assert_eq!(std::fs::read_to_string(dir.join("local.txt")).unwrap(), "prueba");
}

#[test]
fn se_pregunta_la_contrasena_y_se_recuerda() {
    let Some((mut w, dir)) = server(&["a.txt"]) else { return };
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let (got, start) = (asked.clone(), dir.clone());
    w.app.servers.connector = Arc::new(move |server, mut ask| {
        let answer = ask(&format!("{}'s password:", server.authority())).ok_or(ConnectError::Cancelled)?;
        got.lock().unwrap().push(answer);
        spawn(&start)
    });
    w.app.connect_server(address(), false);
    w.until("que pregunte", |a| matches!(a.dialog, Some(Dialog::Secret(_))));
    assert!(w.sees("Contraseña de «prueba@equipo»"));
    w.write("secreto");
    w.press(Key::Enter, Modifiers::NONE);
    listed(&mut w, "");
    assert_eq!(*asked.lock().unwrap(), ["secreto"]);
    assert_eq!(w.names(), ["a.txt"]);
    // Cancelar no enseña ningún error.
    w.app.server_command(&w.ctx.clone(), crate::servers::ServerCommand::Disconnect(address().server));
    w.app.connect_server(address(), false);
    w.until("que vuelva a preguntar", |a| matches!(a.dialog, Some(Dialog::Secret(_))));
    w.press(Key::Escape, Modifiers::NONE);
    w.until("cancelado", |a| a.status.as_ref().is_some_and(|s| s.0 == "Cancelado."));
    assert!(w.app.dialog.is_none());
}

#[test]
fn el_terminal_entra_por_ssh() {
    let Some((mut w, _dir)) = server(&["it's/"]) else { return };
    w.app.s.terminal_shell = "cmd.exe".into();
    connect(&mut w);
    select(&mut w, "it's");
    w.press(Key::Enter, Modifiers::NONE);
    listed(&mut w, "it's");
    w.press(Key::F4, Modifiers::NONE);
    w.finish();
    w.send(vec![]);
    assert!(w.app.terms.open);
    let asked = w.app.ssh_commands.clone();
    assert_eq!(asked.len(), 1);
    let args = &asked[0];
    assert!(args.windows(3).any(|a| a == ["-t", "--", "equipo"]), "{args:?}");
    assert!(args.windows(2).any(|a| a == ["-l", "prueba"]), "{args:?}");
    // La carpeta va entre comillas simples, con la de dentro escapada.
    let order = args.last().unwrap();
    assert!(order.starts_with("cd -- '/") && order.contains(r"it'\''s'; exec"), "{order}");
    // Volver a una carpeta del disco no abre otra sesión del servidor, y la consola de fuera sí.
    w.press(Key::F4, Modifiers::SHIFT);
    assert_eq!(w.app.ssh_commands.len(), 2);
}

#[test]
fn arrastrar_dentro_de_la_ventana() {
    let Some((mut w, dir)) = server(&["docs/", "a.txt"]) else { return };
    connect(&mut w);
    // Windows no sabe llevar lo de un servidor: lo sigue la propia ventana.
    let (from, to) = (w.at("a.txt"), w.at("docs"));
    drag(&mut w, from, to, Modifiers::NONE);
    assert!(w.app.remote_drag.is_some());
    assert!(w.app.dragged.is_empty());
    drop_at(&mut w, to, Modifiers::NONE);
    w.finish();
    assert!(dir.join("docs/a.txt").exists() && !dir.join("a.txt").exists());
}

#[test]
fn por_el_dialogo_y_por_la_barra_de_ruta() {
    let Some((mut w, _dir)) = server(&["docs/", "a.txt"]) else { return };
    w.app.network_command(crate::network::Command::Dialog);
    w.send(vec![]);
    w.pick("SFTP (SSH)");
    w.send(vec![]);
    w.write("equipo");
    w.pick("El de tu configuración de SSH");
    w.write("prueba");
    w.press(Key::Enter, Modifiers::NONE);
    listed(&mut w, "");
    assert_eq!(w.names(), ["docs", "a.txt"]);
    let here = w.app.pane().loc.clone();
    // Queda entre los recientes, y escribir una dirección en la barra lleva allí.
    let recent: Vec<String> = luna_core::remote::recent_servers(&w.app.cfg_dir).iter().map(|a| a.uri()).collect();
    assert_eq!(recent.len(), 1, "{recent:?}");
    let local = Location::Dir(w.path("fotos"));
    w.app.navigate(0, 0, local);
    w.finish();
    w.press(Key::L, Modifiers::COMMAND);
    w.press(Key::A, Modifiers::COMMAND);
    let Location::Remote(r) = &here else { panic!("{here:?}") };
    w.write(&r.join("docs").uri());
    w.press(Key::Enter, Modifiers::NONE);
    listed(&mut w, "docs");
    // Y ahí, una ruta a secas es del mismo servidor.
    w.press(Key::L, Modifiers::COMMAND);
    w.press(Key::A, Modifiers::COMMAND);
    w.write(&r.path);
    w.press(Key::Enter, Modifiers::NONE);
    w.until("arriba", |a| a.pane().loc == here && !a.pane().loading);
}

#[test]
fn los_que_se_anuncian_salen_en_la_barra() {
    use luna_platform::discover::{Announce, Found};
    let Some((mut w, _dir)) = server(&["a.txt"]) else { return };
    // La sección «Red» va al final de la barra: una ventana alta.
    w.size = egui::vec2(1100.0, 1100.0);
    let found = |name: &str, host: &str, port| Found { name: name.into(), host: host.into(), address: None, port, txt: vec![("user".into(), "prueba".into())] };
    w.app.nearby.news(Announce::Up(found("Luna en el móvil", "Movil.local.", 2222)), "este");
    // Este equipo no es un sitio al que ir, ni uno sin puerto.
    w.app.nearby.news(Announce::Up(found("Este mismo", "ESTE.local", 22)), "este");
    w.app.nearby.news(Announce::Up(found("Sin puerto", "otro.local", 0)), "este");
    w.send(vec![]);
    assert!(w.sees("Luna en el móvil") && !w.sees("Este mismo") && !w.sees("Sin puerto"));
    w.pick("Luna en el móvil");
    listed(&mut w, "");
    let Location::Remote(at) = w.app.pane().loc.clone() else { panic!() };
    assert_eq!((at.server.user.as_str(), at.server.host.as_str(), at.server.port), ("prueba", "movil.local", 2222));
    // Una vez dentro sale como conectado, no dos veces.
    assert!(!w.sees("Luna en el móvil") && w.sees("prueba@movil.local:2222 (SFTP)"));
    w.app.server_command(&w.ctx.clone(), crate::servers::ServerCommand::Disconnect(at.server));
    w.send(vec![]);
    assert!(w.sees("Luna en el móvil"));
    w.app.nearby.news(Announce::Down("Luna en el móvil".into()), "este");
    w.send(vec![]);
    assert!(!w.sees("Luna en el móvil"));
}

#[test]
fn si_solo_da_sftp_se_dice() {
    let Some((mut w, _dir)) = server(&["a.txt"]) else { return };
    w.app.servers.checker = Arc::new(|_, _, _| Err(NoShell::SftpOnly));
    connect(&mut w);
    w.press(Key::F4, Modifiers::NONE);
    w.until("que lo diga", |a| matches!(a.dialog, Some(Dialog::Errors { .. })));
    assert!(w.sees("«equipo» solo permite transferir archivos (SFTP): no hay terminal."));
    assert!(w.app.ssh_commands.is_empty() && !w.app.terms.open);
}
