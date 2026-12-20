//! SFTP versión 3 (draft-ietf-secsh-filexfer-02) sobre un canal ya abierto: la entrada y la
//! salida de `ssh -s … sftp`. El cifrado y la identificación son de `ssh`; aquí solo van los
//! mensajes. Los archivos viajan con varias peticiones a la vez, para no esperar cada trozo.

use super::{RemoteEntry, RemoteFs};
use std::collections::VecDeque;
use std::io::{self, Read, Write};

const INIT: u8 = 1;
const VERSION: u8 = 2;
const OPEN: u8 = 3;
const CLOSE: u8 = 4;
const READ: u8 = 5;
const WRITE: u8 = 6;
const LSTAT: u8 = 7;
const OPENDIR: u8 = 11;
const READDIR: u8 = 12;
const REMOVE: u8 = 13;
const MKDIR: u8 = 14;
const RMDIR: u8 = 15;
const REALPATH: u8 = 16;
const STAT: u8 = 17;
const RENAME: u8 = 18;
const STATUS: u8 = 101;
const HANDLE: u8 = 102;
const DATA: u8 = 103;
const NAME: u8 = 104;
const ATTRS: u8 = 105;
const EXTENDED: u8 = 200;

const EOF: u32 = 1;
const NO_SUCH_FILE: u32 = 2;
const DENIED: u32 = 3;
const UNSUPPORTED: u32 = 8;

const F_READ: u32 = 0x01;
const F_WRITE: u32 = 0x02;
const F_CREAT: u32 = 0x08;
const F_TRUNC: u32 = 0x10;
const F_EXCL: u32 = 0x20;

const CHUNK: usize = 32 * 1024;
const IN_FLIGHT: usize = 16;
const MAX_PACKET: usize = 4 << 20;
const POSIX_RENAME: &str = "posix-rename@openssh.com";

pub struct Sftp {
    input: Box<dyn Read + Send>,
    output: Box<dyn Write + Send>,
    next: u32,
    posix_rename: bool,
    dead: bool,
    /// Lo que sostiene el canal (el proceso de `ssh`): se suelta con la sesión.
    _guard: Option<Box<dyn Send>>,
}

/// Lectura de los campos de un mensaje.
struct Body {
    bytes: Vec<u8>,
    at: usize,
}

fn garbled() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "respuesta SFTP incomprensible")
}

impl Body {
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        let end = self.at.checked_add(n).filter(|end| *end <= self.bytes.len()).ok_or_else(garbled)?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().map_err(|_| garbled())?))
    }

    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().map_err(|_| garbled())?))
    }

    fn string(&mut self) -> io::Result<Vec<u8>> {
        let n = self.u32()? as usize;
        Ok(self.take(n)?.to_vec())
    }

    fn text(&mut self) -> io::Result<String> {
        Ok(String::from_utf8_lossy(&self.string()?).into_owned())
    }

    fn attrs(&mut self) -> io::Result<Attrs> {
        let flags = self.u32()?;
        let mut a = Attrs::default();
        if flags & 0x1 != 0 {
            a.size = self.u64()?;
        }
        if flags & 0x2 != 0 {
            self.take(8)?;
        }
        if flags & 0x4 != 0 {
            a.mode = self.u32()?;
        }
        if flags & 0x8 != 0 {
            self.take(4)?;
            a.mtime = self.u32()?;
        }
        if flags & 0x8000_0000 != 0 {
            for _ in 0..self.u32()? {
                self.string()?;
                self.string()?;
            }
        }
        Ok(a)
    }
}

#[derive(Default, Clone, Copy)]
struct Attrs {
    size: u64,
    mode: u32,
    mtime: u32,
}

impl Attrs {
    fn is_dir(&self) -> bool {
        self.mode & 0o170_000 == 0o040_000
    }

    fn is_link(&self) -> bool {
        self.mode & 0o170_000 == 0o120_000
    }

    fn entry(&self, name: String) -> RemoteEntry {
        RemoteEntry { name, is_dir: self.is_dir(), is_link: self.is_link(), broken: false, size: self.size, mtime: i64::from(self.mtime) }
    }
}

fn put(body: &mut Vec<u8>, bytes: &[u8]) {
    body.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    body.extend_from_slice(bytes);
}

fn one(text: &str) -> Vec<u8> {
    let mut b = Vec::new();
    put(&mut b, text.as_bytes());
    b
}

fn status_error(code: u32, message: String) -> io::Error {
    let kind = match code {
        NO_SUCH_FILE => io::ErrorKind::NotFound,
        DENIED => io::ErrorKind::PermissionDenied,
        UNSUPPORTED => io::ErrorKind::Unsupported,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, if message.is_empty() { format!("error SFTP {code}") } else { message })
}

/// El error que trae un `STATUS`, o `None` si dice que todo ha ido bien.
fn status(body: &mut Body) -> io::Result<Option<(u32, io::Error)>> {
    let code = body.u32()?;
    let message = body.text().unwrap_or_default();
    Ok((code != 0).then(|| (code, status_error(code, message))))
}

fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "cancelado")
}

impl Sftp {
    pub fn new(input: Box<dyn Read + Send>, output: Box<dyn Write + Send>, guard: Option<Box<dyn Send>>) -> io::Result<Sftp> {
        let mut s = Sftp { input, output, next: 0, posix_rename: false, dead: false, _guard: guard };
        s.write_packet(INIT, &3u32.to_be_bytes())?;
        let (kind, mut body) = s.packet()?;
        if kind != VERSION {
            return Err(garbled());
        }
        body.u32()?;
        while body.at < body.bytes.len() {
            let name = body.text()?;
            body.string()?;
            s.posix_rename |= name == POSIX_RENAME;
        }
        Ok(s)
    }

    fn write_packet(&mut self, kind: u8, rest: &[u8]) -> io::Result<()> {
        let mut packet = Vec::with_capacity(rest.len() + 5);
        packet.extend_from_slice(&(rest.len() as u32 + 1).to_be_bytes());
        packet.push(kind);
        packet.extend_from_slice(rest);
        let sent = self.output.write_all(&packet).and_then(|()| self.output.flush());
        self.dead |= sent.is_err();
        sent
    }

    fn send(&mut self, kind: u8, body: &[u8]) -> io::Result<u32> {
        self.next = self.next.wrapping_add(1);
        let id = self.next;
        let mut rest = Vec::with_capacity(body.len() + 4);
        rest.extend_from_slice(&id.to_be_bytes());
        rest.extend_from_slice(body);
        self.write_packet(kind, &rest)?;
        Ok(id)
    }

    fn packet(&mut self) -> io::Result<(u8, Body)> {
        let read = (|| {
            let mut head = [0u8; 4];
            self.input.read_exact(&mut head)?;
            let n = u32::from_be_bytes(head) as usize;
            if n == 0 || n > MAX_PACKET {
                return Err(garbled());
            }
            let mut bytes = vec![0; n];
            self.input.read_exact(&mut bytes)?;
            Ok((bytes[0], Body { bytes, at: 1 }))
        })();
        self.dead |= read.is_err();
        read
    }

    /// La siguiente respuesta, sea de la petición que sea.
    fn reply(&mut self) -> io::Result<(u8, u32, Body)> {
        let (kind, mut body) = self.packet()?;
        let id = body.u32()?;
        Ok((kind, id, body))
    }

    /// Pide y espera la respuesta a eso.
    fn call(&mut self, kind: u8, request: &[u8]) -> io::Result<(u8, Body)> {
        let id = self.send(kind, request)?;
        let (kind, got, body) = self.reply()?;
        if got != id {
            self.dead = true;
            return Err(garbled());
        }
        Ok((kind, body))
    }

    /// Una orden que solo contesta si ha ido bien.
    fn order(&mut self, kind: u8, request: &[u8]) -> io::Result<()> {
        match self.call(kind, request)? {
            (STATUS, mut body) => status(&mut body)?.map_or(Ok(()), |(_, e)| Err(e)),
            _ => Err(garbled()),
        }
    }

    /// Lo que se esperaba, o el error que ha llegado en su lugar.
    fn expect(&mut self, kind: u8, request: &[u8], want: u8) -> io::Result<Body> {
        match self.call(kind, request)? {
            (got, body) if got == want => Ok(body),
            (STATUS, mut body) => Err(status(&mut body)?.map_or_else(garbled, |(_, e)| e)),
            _ => Err(garbled()),
        }
    }

    fn open(&mut self, kind: u8, request: &[u8]) -> io::Result<Vec<u8>> {
        self.expect(kind, request, HANDLE)?.string()
    }

    fn close(&mut self, handle: &[u8]) -> io::Result<()> {
        let mut b = Vec::new();
        put(&mut b, handle);
        self.order(CLOSE, &b)
    }

    fn open_file(&mut self, path: &str, flags: u32) -> io::Result<Vec<u8>> {
        let mut b = one(path);
        b.extend_from_slice(&flags.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes());
        self.open(OPEN, &b)
    }

    fn attrs(&mut self, kind: u8, path: &str) -> io::Result<Option<Attrs>> {
        match self.expect(kind, &one(path), ATTRS) {
            Ok(mut body) => body.attrs().map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Qué hay al otro lado de cada enlace, preguntando por tandas.
    fn follow(&mut self, dir: &str, entries: &mut [RemoteEntry]) -> io::Result<()> {
        let links: Vec<usize> = (0..entries.len()).filter(|i| entries[*i].is_link).collect();
        for batch in links.chunks(IN_FLIGHT * 2) {
            let mut ids = Vec::new();
            for &i in batch {
                let path = format!("{}/{}", dir.trim_end_matches('/'), entries[i].name);
                ids.push((self.send(STAT, &one(&path))?, i));
            }
            for _ in batch {
                let (kind, id, mut body) = self.reply()?;
                let i = ids.iter().find(|(x, _)| *x == id).map(|(_, i)| *i).ok_or_else(garbled)?;
                let e = &mut entries[i];
                if kind == ATTRS {
                    let a = body.attrs()?;
                    (e.is_dir, e.size, e.mtime) = (a.is_dir(), a.size, i64::from(a.mtime));
                } else {
                    e.broken = true;
                }
            }
        }
        Ok(())
    }

    fn read_names(&mut self, handle: &[u8]) -> io::Result<Vec<RemoteEntry>> {
        let mut request = Vec::new();
        put(&mut request, handle);
        let mut out = Vec::new();
        loop {
            match self.call(READDIR, &request)? {
                (NAME, mut body) => {
                    for _ in 0..body.u32()? {
                        let name = body.text()?;
                        body.string()?;
                        let attrs = body.attrs()?;
                        if name != "." && name != ".." && !name.contains('/') && !name.is_empty() {
                            out.push(attrs.entry(name));
                        }
                    }
                }
                (STATUS, mut body) => {
                    return match status(&mut body)? {
                        Some((EOF, _)) => Ok(out),
                        Some((_, e)) => Err(e),
                        None => Err(garbled()),
                    }
                }
                _ => return Err(garbled()),
            }
        }
    }

    fn receive(&mut self, handle: &[u8], to: &mut dyn Write, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        struct Slot {
            id: u32,
            offset: u64,
            len: usize,
            data: Option<Vec<u8>>,
            end: bool,
        }
        let ask = |s: &mut Sftp, offset: u64, len: usize| -> io::Result<Slot> {
            let mut b = Vec::new();
            put(&mut b, handle);
            b.extend_from_slice(&offset.to_be_bytes());
            b.extend_from_slice(&(len as u32).to_be_bytes());
            Ok(Slot { id: s.send(READ, &b)?, offset, len, data: None, end: false })
        };
        // En el orden del archivo: se escribe por delante según van llegando.
        let mut queue: VecDeque<Slot> = VecDeque::new();
        let (mut offset, mut stop, mut finished) = (0u64, false, false);
        let mut error: Option<io::Error> = None;
        loop {
            while !stop && queue.len() < IN_FLIGHT {
                queue.push_back(ask(self, offset, CHUNK)?);
                offset += CHUNK as u64;
            }
            if queue.is_empty() {
                break;
            }
            if queue.front().is_some_and(|s| s.data.is_none() && !s.end) {
                let (kind, id, mut body) = self.reply()?;
                let i = queue.iter().position(|s| s.id == id).ok_or_else(garbled)?;
                match kind {
                    DATA => {
                        let data = body.string()?;
                        let (at, len) = (queue[i].offset, queue[i].len);
                        if data.is_empty() || data.len() > len {
                            return Err(garbled());
                        }
                        // Ha llegado menos de lo pedido: el resto va justo detrás.
                        if data.len() < len && error.is_none() && !finished {
                            let rest = ask(self, at + data.len() as u64, len - data.len())?;
                            queue.insert(i + 1, rest);
                        }
                        queue[i].data = Some(data);
                    }
                    STATUS => {
                        stop = true;
                        match status(&mut body)? {
                            Some((EOF, _)) => queue[i].end = true,
                            Some((_, e)) => {
                                queue[i].data = Some(Vec::new());
                                error.get_or_insert(e);
                            }
                            None => return Err(garbled()),
                        }
                    }
                    _ => return Err(garbled()),
                }
                continue;
            }
            let Some(slot) = queue.pop_front() else { break };
            finished |= slot.end;
            let Some(data) = slot.data.filter(|d| !d.is_empty() && !finished && error.is_none()) else { continue };
            if let Err(e) = to.write_all(&data) {
                (error, stop) = (Some(e), true);
            } else if !step(data.len() as u64) {
                (error, stop) = (Some(cancelled()), true);
            }
        }
        error.map_or(Ok(()), Err)
    }

    fn give(&mut self, handle: &[u8], from: &mut dyn Read, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        let acknowledge = |s: &mut Sftp, error: &mut Option<io::Error>| -> io::Result<()> {
            match s.reply()? {
                (STATUS, _, mut body) => {
                    if let Some((_, e)) = status(&mut body)? {
                        error.get_or_insert(e);
                    }
                    Ok(())
                }
                _ => Err(garbled()),
            }
        };
        let mut chunk = vec![0; CHUNK];
        let (mut offset, mut pending) = (0u64, 0usize);
        let mut error = None;
        while error.is_none() {
            let mut n = 0;
            while n < CHUNK {
                match from.read(&mut chunk[n..]) {
                    Ok(0) => break,
                    Ok(got) => n += got,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        error = Some(e);
                        break;
                    }
                }
            }
            if n == 0 || error.is_some() {
                break;
            }
            let mut b = Vec::with_capacity(n + 64);
            put(&mut b, handle);
            b.extend_from_slice(&offset.to_be_bytes());
            put(&mut b, &chunk[..n]);
            self.send(WRITE, &b)?;
            (offset, pending) = (offset + n as u64, pending + 1);
            if !step(n as u64) {
                error = Some(cancelled());
            }
            while pending >= IN_FLIGHT {
                acknowledge(self, &mut error)?;
                pending -= 1;
            }
        }
        for _ in 0..pending {
            acknowledge(self, &mut error)?;
        }
        error.map_or(Ok(()), Err)
    }
}

impl RemoteFs for Sftp {
    fn alive(&self) -> bool {
        !self.dead
    }

    fn home(&mut self) -> io::Result<String> {
        let mut body = self.expect(REALPATH, &one("."), NAME)?;
        if body.u32()? == 0 {
            return Err(garbled());
        }
        body.text()
    }

    fn list(&mut self, dir: &str) -> io::Result<Vec<RemoteEntry>> {
        let handle = self.open(OPENDIR, &one(dir))?;
        let listed = self.read_names(&handle);
        if !self.dead {
            self.close(&handle)?;
        }
        let mut out = listed?;
        self.follow(dir, &mut out)?;
        Ok(out)
    }

    fn stat(&mut self, path: &str) -> io::Result<Option<RemoteEntry>> {
        let name = path.rsplit('/').next().unwrap_or("").to_owned();
        Ok(self.attrs(STAT, path)?.map(|a| a.entry(name)))
    }

    fn lstat(&mut self, path: &str) -> io::Result<Option<RemoteEntry>> {
        let name = path.rsplit('/').next().unwrap_or("").to_owned();
        Ok(self.attrs(LSTAT, path)?.map(|a| a.entry(name)))
    }

    fn mkdir(&mut self, path: &str) -> io::Result<()> {
        let mut b = one(path);
        b.extend_from_slice(&0u32.to_be_bytes());
        self.order(MKDIR, &b)
    }

    fn create(&mut self, path: &str) -> io::Result<()> {
        let handle = self.open_file(path, F_WRITE | F_CREAT | F_EXCL)?;
        self.close(&handle)
    }

    fn remove_file(&mut self, path: &str) -> io::Result<()> {
        self.order(REMOVE, &one(path))
    }

    fn remove_dir(&mut self, path: &str) -> io::Result<()> {
        self.order(RMDIR, &one(path))
    }

    fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        let mut b = one(from);
        put(&mut b, to.as_bytes());
        self.order(RENAME, &b)
    }

    fn replace(&mut self, from: &str, to: &str) -> io::Result<()> {
        if self.posix_rename {
            let mut b = one(POSIX_RENAME);
            put(&mut b, from.as_bytes());
            put(&mut b, to.as_bytes());
            return self.order(EXTENDED, &b);
        }
        match self.remove_file(to) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        self.rename(from, to)
    }

    fn download(&mut self, path: &str, to: &mut dyn Write, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        let handle = self.open_file(path, F_READ)?;
        let got = self.receive(&handle, to, step);
        if !self.dead {
            let closed = self.close(&handle);
            got?;
            return closed;
        }
        got
    }

    fn upload(&mut self, from: &mut dyn Read, path: &str, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        let handle = self.open_file(path, F_WRITE | F_CREAT | F_TRUNC)?;
        let sent = self.give(&handle, from, step);
        if !self.dead {
            let closed = self.close(&handle);
            sent?;
            return closed;
        }
        sent
    }
}
