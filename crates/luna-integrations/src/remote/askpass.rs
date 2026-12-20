//! Las preguntas de `ssh` (contraseña, frase de paso, clave del servidor) contestadas desde
//! Luna. `ssh` ejecuta el programa de `SSH_ASKPASS` con la pregunta: ese programa es Luna, que
//! la manda por una conexión local a la ventana que está conectando y escribe la respuesta.
//! Nada se guarda en disco ni va en la línea de órdenes.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// La variable con la que Luna sabe que la han llamado para preguntar.
pub const ENV: &str = "LUNA_ASKPASS";

const MAX: u64 = 8 * 1024;

/// Escucha mientras viva.
pub struct Askpass {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
}

impl Askpass {
    /// `answer` recibe la pregunta; `None` es que no se quiere contestar.
    pub fn listen(mut answer: impl FnMut(&str) -> Option<String> + Send + 'static) -> io::Result<Askpass> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        // Las semillas de `RandomState` las da el sistema.
        let random = || RandomState::new().build_hasher().finish();
        let token = format!("{:016x}{:016x}", random(), random());
        let stop = Arc::new(AtomicBool::new(false));
        let (wanted, stopped) = (token.clone(), stop.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    break;
                }
                if let Ok(stream) = stream {
                    let _ = serve(stream, &wanted, &mut answer);
                }
            }
        });
        Ok(Askpass { addr, token, stop })
    }

    /// Lo que va en [`ENV`].
    pub fn value(&self) -> String {
        format!("{} {}", self.addr, self.token)
    }
}

impl Drop for Askpass {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
    }
}

fn serve(mut stream: TcpStream, token: &str, answer: &mut impl FnMut(&str) -> Option<String>) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut request = String::new();
    (&mut stream).take(MAX).read_to_string(&mut request)?;
    let Some(prompt) = request.strip_prefix(token).and_then(|r| r.strip_prefix('\n')) else { return Ok(()) };
    match answer(prompt) {
        Some(a) => stream.write_all(format!("+{a}").as_bytes()),
        None => stream.write_all(b"-"),
    }
}

/// El lado de quien pregunta. `None` si no hay respuesta.
pub fn ask(value: &str, prompt: &str) -> Option<String> {
    let (addr, token) = value.split_once(' ')?;
    let mut stream = TcpStream::connect(addr.parse::<SocketAddr>().ok().filter(|a| a.ip().is_loopback())?).ok()?;
    stream.write_all(format!("{token}\n{prompt}").as_bytes()).ok()?;
    stream.shutdown(Shutdown::Write).ok()?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).ok()?;
    reply.strip_prefix('+').map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contesta_solo_a_quien_trae_la_contrasena_de_paso() {
        let server = Askpass::listen(|prompt| (!prompt.contains("no")).then(|| format!("respuesta a {prompt}"))).unwrap();
        let value = server.value();
        assert_eq!(ask(&value, "clave: ").as_deref(), Some("respuesta a clave: "));
        assert_eq!(ask(&value, "esta no"), None);
        let (addr, _) = value.split_once(' ').unwrap();
        assert_eq!(ask(&format!("{addr} 0000"), "clave: "), None);
        assert_eq!(ask("203.0.113.1:9 x", "clave: "), None);
    }
}
