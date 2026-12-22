//! Luna para Windows.
// También en las versiones de depuración: Luna nunca abre una consola al arrancar.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;

fn main() {
    atajar_panicos();
    // Lanzado por `ssh` para preguntar una contraseña o confirmar la clave de un servidor: se
    // lo pide a la ventana que está conectando y escribe la respuesta.
    if let Ok(value) = std::env::var(luna_integrations::remote::askpass::ENV) {
        let prompt = std::env::args().nth(1).unwrap_or_default();
        match luna_integrations::remote::askpass::ask(&value, &prompt) {
            Some(answer) => println!("{answer}"),
            None => std::process::exit(1),
        }
        return;
    }
    // Lanzado por la propia Luna con permiso de administrador, para una sola cosa (L20).
    let all: Vec<String> = std::env::args().skip(1).collect();
    if all.first().is_some_and(|a| a == luna_ui::ADMIN_HELPER) {
        std::process::exit(luna_ui::admin_helper(&all[1..]));
    }
    // CLI-01…04: cada carpeta o archivo abre una pestaña (un archivo, su carpeta con él
    // seleccionado); `file://` es una ruta; las demás opciones se dejan fuera.
    let mut args: Vec<String> = Vec::new();
    let mut options = luna_ui::Options::default();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("luna {}", luna_core::version());
                return;
            }
            "--help" | "-h" => {
                println!("luna [CARPETA|ARCHIVO…]\n\n  --new-window  en una ventana aparte, aunque ya haya una\n  --select      enseña cada elemento en su carpeta, seleccionado\n  --version     la versión\n  --help        esta ayuda");
                return;
            }
            "--new-window" => options.new_window = true,
            "--select" => options.select = true,
            // Lo lanza el desinstalador, con permiso de administrador.
            luna_platform::default_manager::FORGET_USERS => return luna_platform::default_manager::forget_users(),
            // Al iniciar sesión, si `Win+E` abre Luna.
            luna_platform::default_manager::FREE_WIN_E => return luna_platform::default_manager::wait_to_free_win_e(),
            #[cfg(target_os = "linux")]
            luna_platform::default_manager::SERVICE => {
                if let Err(e) = luna_platform::file_manager1::serve() {
                    eprintln!("luna: {e}");
                    std::process::exit(1);
                }
                return;
            }
            other if other.starts_with('-') => {}
            _ => args.push(arg),
        }
    }
    if let Err(e) = luna_ui::run(args, options) {
        luna_platform::message_box("Luna", &format!("No se pudo abrir la ventana: {e}"));
        std::process::exit(1);
    }
}

/// Deja el mensaje y la pila de cada pánico en la consola y en `caché/panic.log`, para saber
/// por qué se cerró Luna cuando no hay una ventana de error que lo diga.
fn atajar_panicos() {
    let por_defecto = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let mensaje = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "sin mensaje".to_string()
        };
        let sitio = info.location().map_or_else(String::new, |l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let pila = std::backtrace::Backtrace::force_capture();
        let texto = format!("Luna se ha caído\n\npánico: {mensaje}\nen: {sitio}\n\n{pila}\n");
        eprintln!("{texto}");
        if let Some(dir) = carpeta_caché() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("panic.log"), &texto);
        }
        por_defecto(info);
    }));
}

fn carpeta_caché() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Luna"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .map(|p| p.join("luna-rs"))
    }
}
