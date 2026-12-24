//! El índice de archivos del escritorio, el mismo que usa Nautilus: LocalSearch (antes, Tracker).
//! Lleva al día los nombres de lo que hay en la carpeta personal y el texto de sus documentos, y
//! contesta sin recorrer el disco. Se le pregunta por el bus, que lo arranca si hace falta. Donde
//! no está, no contesta y se busca como siempre.

use crate::{Indexed, IndexQuery};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zbus::blocking::{connection, Connection};
use zbus::zvariant::{Fd, Value};

/// El de ahora y como se llamaba antes: hay sistemas con el antiguo.
const NAMES: [&str; 2] = ["org.freedesktop.LocalSearch3", "org.freedesktop.Tracker3.Miner.Files"];

/// Lo que el índice sabe de dentro de `root`; nada, si no está o `stop` dice que ya no hace falta.
pub fn ask_index(root: &Path, query: &IndexQuery, stop: &dyn Fn() -> bool) -> Vec<Indexed> {
    let bus = || connection::Builder::session()?.method_timeout(Duration::from_secs(20)).build();
    ask(bus, root, query, stop).unwrap_or_default()
}

fn ask(bus: impl FnOnce() -> zbus::Result<Connection> + Send + 'static, root: &Path, query: &IndexQuery, stop: &dyn Fn() -> bool) -> Option<Vec<Indexed>> {
    let mut inside = uri(root);
    if !inside.ends_with('/') {
        inside.push('/');
    }
    let mut words = HashMap::from([("root", inside)]);
    if let IndexQuery::Name(text) | IndexQuery::Text(text) = query {
        // Entre comillas, las palabras seguidas; el asterisco, que la última puede ir a medias.
        words.insert("text", format!("\"{}*\"", text.replace('"', " ")));
    }
    // `fts:match` va por el índice de palabras y contesta en milisegundos; mirar nombre a nombre
    // (CONTAINS) o pedirle el trozo que lo dice (fts:snippet) puede llevarle segundos.
    let sparql = match query {
        IndexQuery::Name(_) => {
            "SELECT ?url { GRAPH tracker:FileSystem {
                ?file a nfo:FileDataObject ; nie:url ?url ; fts:match ~text . FILTER (STRSTARTS(?url, ~root)) } }"
        }
        // El texto, solo de lo que Luna no sabe leer.
        IndexQuery::Text(_) => {
            "SELECT ?url ?date (IF(REGEX(?url, '[.](epub|ppt|pps|pot|abw|oxps|xps|ps)$', 'i'), ?text, '') AS ?said) {
                GRAPH tracker:Documents { ?content nie:isStoredAs ?file ; nie:plainTextContent ?text ; fts:match ~text }
                GRAPH tracker:FileSystem { ?file nie:url ?url ; nfo:fileLastModified ?date . FILTER (STRSTARTS(?url, ~root)) } }"
        }
        IndexQuery::Documents => {
            "SELECT ?url ?date {
                GRAPH tracker:Documents { ?content nie:isStoredAs ?file ; nie:plainTextContent ?text }
                GRAPH tracker:FileSystem { ?file nie:url ?url ; nfo:fileLastModified ?date . FILTER (STRSTARTS(?url, ~root)) } }"
        }
    };
    let (from, to) = std::io::pipe().ok()?;
    // En su hilo: hay versiones que no contestan hasta haberlo escrito todo.
    let call = std::thread::spawn(move || {
        let bus = bus()?;
        let words: HashMap<&str, Value> = words.iter().map(|(k, v)| (*k, Value::from(v.as_str()))).collect();
        let ask = |name| {
            let body = (sparql, Fd::from(to.as_fd()), &words);
            bus.call_method(Some(name), "/org/freedesktop/Tracker3/Endpoint", Some("org.freedesktop.Tracker3.Endpoint"), "Query", &body)
        };
        ask(NAMES[0]).or_else(|_| ask(NAMES[1])).map(drop)
    });
    let data = read(from, stop)?;
    call.join().ok()?.ok()?;
    Some(rows(&data).into_iter().filter_map(indexed).collect())
}

/// Todo lo que llega por la tubería.
fn read(mut from: std::io::PipeReader, stop: &dyn Fn() -> bool) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut part = vec![0; 64 << 10];
    while !stop() {
        let wait = Timespec { tv_sec: 0, tv_nsec: 50_000_000 };
        if poll(&mut [PollFd::new(&from, PollFlags::IN)], Some(&wait)).unwrap_or(0) == 0 {
            continue;
        }
        match from.read(&mut part).ok()? {
            0 => return Some(data),
            n => data.extend_from_slice(&part[..n]),
        }
    }
    None
}

/// Las filas. Cada una: cuántas columnas tiene, de qué tipo son, dónde acaba cada una y sus
/// textos, con un cero detrás.
fn rows(mut data: &[u8]) -> Vec<Vec<String>> {
    fn number(data: &mut &[u8]) -> Option<usize> {
        let (n, rest) = data.split_first_chunk::<4>()?;
        *data = rest;
        usize::try_from(i32::from_ne_bytes(*n)).ok()
    }
    let mut row = || {
        let columns = number(&mut data).filter(|n| *n < 100)?;
        let ends: Vec<usize> = (0..columns * 2).map(|_| number(&mut data)).collect::<Option<_>>()?;
        let mut at = 0;
        let mut texts = Vec::with_capacity(columns);
        for end in &ends[columns..] {
            texts.push(String::from_utf8_lossy(data.get(at..*end)?).into_owned());
            at = end + 1;
        }
        data = data.get(at..)?;
        Some(texts)
    };
    std::iter::from_fn(|| row()).collect()
}

fn indexed(row: Vec<String>) -> Option<Indexed> {
    let mut row = row.into_iter();
    let bytes = percent_encoding::percent_decode_str(row.next()?.strip_prefix("file://")?).collect();
    let mtime = row.next().and_then(|date| chrono::DateTime::parse_from_rfc3339(&date).ok()).map_or(0, |date| date.timestamp());
    Some(Indexed { path: PathBuf::from(OsString::from_vec(bytes)), mtime, text: row.next().unwrap_or_default() })
}

/// Como escribe las direcciones GLib, que es como están en el índice.
fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"!$&'()*+,-./:=@_~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use zbus::blocking::connection::Builder;
    use zbus::zvariant::OwnedValue;

    /// Una fila como las que manda el índice.
    fn row(texts: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut number = |n: usize| out.extend((n as i32).to_ne_bytes());
        number(texts.len());
        texts.iter().for_each(|_| number(2));
        let mut end = 0;
        for text in texts {
            number(end + text.len());
            end += text.len() + 1;
        }
        texts.iter().for_each(|t| out.extend([t.as_bytes(), &[0]].concat()));
        out
    }

    /// Un índice de mentira: contesta lo que se le dio y apunta lo que le preguntan.
    struct Fake(Vec<u8>, std::sync::mpsc::Sender<HashMap<String, String>>);

    #[zbus::interface(name = "org.freedesktop.Tracker3.Endpoint")]
    impl Fake {
        fn query(&self, _sparql: String, output: zbus::zvariant::OwnedFd, words: HashMap<String, OwnedValue>) -> Vec<String> {
            let mut output = std::fs::File::from(OwnedFd::from(output));
            // Más de lo que cabe en la tubería: no se contesta hasta que Luna lo ha leído.
            let _ = output.write_all(&self.0);
            let _ = self.1.send(words.into_iter().map(|(k, v)| (k, String::try_from(v).unwrap())).collect());
            vec!["url".into()]
        }
    }

    /// Lo que se entiende de `answer` y las palabras que se mandaron.
    fn asked(root: &str, query: IndexQuery, answer: Vec<u8>) -> (Option<Vec<Indexed>>, HashMap<String, String>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let b = Builder::async_io_unix_stream(theirs).server(zbus::Guid::generate()).unwrap().p2p();
            b.serve_at("/org/freedesktop/Tracker3/Endpoint", Fake(answer, tell)).unwrap().build().unwrap()
        });
        let found = ask(|| Builder::async_io_unix_stream(ours).p2p().build(), Path::new(root), &query, &|| false);
        let words = told.try_recv().unwrap_or_default();
        drop(server.join().unwrap());
        (found, words)
    }

    #[test]
    fn pregunta_y_entiende_lo_que_contesta() {
        let long = "x".repeat(300_000);
        let answer = [
            row(&["file:///home/ana/un%20a%C3%B1o.pdf", "2026-12-24T12:45:53.890798Z", ""]),
            row(&["file:///home/ana/libro.epub", "2026-12-24T12:45:53Z", &long]),
            row(&["sftp://otro/sitio", "2026-12-24T12:45:53Z", ""]),
        ];
        let (found, words) = asked("/home/ana ñ", IndexQuery::Text("de \"la".into()), answer.concat());
        let at = |path: &str, text: &str| Indexed { path: path.into(), mtime: 1798116353, text: text.into() };
        assert_eq!(found.unwrap(), [at("/home/ana/un año.pdf", ""), at("/home/ana/libro.epub", &long)]);
        assert_eq!(words, [("root", "file:///home/ana%20%C3%B1/"), ("text", "\"de  la*\"")].map(|(k, v)| (k.into(), v.into())).into());
    }

    #[test]
    fn los_nombres_no_traen_fecha() {
        let (found, words) = asked("/", IndexQuery::Name("año".into()), row(&["file:///a%C3%B1o"]));
        assert_eq!(found.unwrap(), [Indexed { path: "/año".into(), ..Default::default() }]);
        assert_eq!(words["root"], "file:///");
        assert_eq!(asked("/", IndexQuery::Documents, Vec::new()).0, Some(Vec::new()));
    }

    #[test]
    fn sin_indice_o_sin_ganas_no_hay_nada() {
        let nobody = || Err(zbus::Error::Failure("no hay bus".into()));
        assert_eq!(ask(nobody, Path::new("/"), &IndexQuery::Documents, &|| false), None);
        assert_eq!(ask(nobody, Path::new("/"), &IndexQuery::Documents, &|| true), None);
        // Una respuesta a medias: vale hasta donde llega.
        let whole = row(&["file:///a", "b"]);
        assert_eq!(rows(&[&whole[..], &whole[..9]].concat()), [["file:///a", "b"]]);
        assert_eq!(rows(&[255; 64]).len(), 0);
    }
}
