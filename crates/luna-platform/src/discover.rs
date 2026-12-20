//! Lo que anuncia la red local por DNS-SD (L19), con la API de Windows: qué servicios hay de un
//! tipo (`_sftp-ssh._tcp`), dónde están y cuándo se van.

/// Un servicio anunciado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// El nombre con el que se anuncia («Luna en Pixel 8»): lo que distingue uno de otro.
    pub name: String,
    /// El equipo, como `equipo.local`.
    pub host: String,
    /// Su dirección IPv4, si la ha dado.
    pub address: Option<String>,
    pub port: u16,
    /// Lo que añade el anuncio (`user=…`).
    pub txt: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Announce {
    /// Ha aparecido o ha cambiado.
    Up(Found),
    /// Se ha retirado el que se llamaba así.
    Down(String),
}

#[cfg(windows)]
pub use self::windows_dns::{advertise, browse, Advert, Browser};

#[cfg(not(windows))]
pub struct Browser;

#[cfg(not(windows))]
pub fn browse(_service: &str, _on: impl Fn(Announce) + Send + Sync + 'static) -> Option<Browser> {
    None
}

/// El nombre de la instancia en `Nombre._sftp-ssh._tcp.local`, sin los escapes del DNS.
fn label(full: &str, suffix: &str) -> Option<String> {
    let full = full.trim_end_matches('.');
    let cut = full.len().checked_sub(suffix.len())?;
    if !full.is_char_boundary(cut) || !full[cut..].eq_ignore_ascii_case(suffix) {
        return None;
    }
    let raw = full[..cut].strip_suffix('.')?.as_bytes();
    // `\DDD` (en decimal) es ese byte y `\x`, `x`.
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'\\' && i + 3 < raw.len() && raw[i + 1..=i + 3].iter().all(u8::is_ascii_digit) {
            out.push(raw[i + 1..=i + 3].iter().fold(0u32, |n, d| n * 10 + u32::from(d - b'0')) as u8);
            i += 4;
        } else if raw[i] == b'\\' && i + 1 < raw.len() {
            out.push(raw[i + 1]);
            i += 2;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    let name = String::from_utf8_lossy(&out).into_owned();
    (!name.is_empty()).then_some(name)
}

#[cfg(windows)]
mod windows_dns {
    use super::{label, Announce, Found};
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::net::Ipv4Addr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::Duration;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::NetworkManagement::Dns::*;

    /// La petición se ha quedado en marcha.
    const PENDING: i32 = 9506;

    type On = Arc<dyn Fn(Announce) + Send + Sync>;

    // A Windows solo se le da un número: lo que llegue cuando ya no está en su tabla se
    // ignora, y no hay memoria que se pueda soltar antes de tiempo.
    static BROWSERS: Mutex<Option<HashMap<usize, (String, On)>>> = Mutex::new(None);
    static RESOLVES: Mutex<Option<HashMap<usize, Arc<Asked>>>> = Mutex::new(None);
    static ADVERTS: Mutex<Option<HashMap<usize, Sender<u32>>>> = Mutex::new(None);
    static NEXT: AtomicUsize = AtomicUsize::new(1);

    fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// # Safety
    /// `p` es nulo o una cadena terminada en cero que sigue viva.
    unsafe fn text(p: PWSTR) -> String {
        if p.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(p.as_wide())
        }
    }

    /// Mientras viva se sigue escuchando.
    pub struct Browser {
        id: usize,
        cancel: Box<DNS_SERVICE_CANCEL>,
    }

    // El asidero para cancelar es un puntero opaco que Windows admite desde cualquier hilo.
    unsafe impl Send for Browser {}

    impl Drop for Browser {
        fn drop(&mut self) {
            lock(&BROWSERS).get_or_insert_with(HashMap::new).remove(&self.id);
            unsafe { DnsServiceBrowseCancel(&*self.cancel) };
        }
    }

    pub fn browse(service: &str, on: impl Fn(Announce) + Send + Sync + 'static) -> Option<Browser> {
        let query = format!("{service}.local");
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        lock(&BROWSERS).get_or_insert_with(HashMap::new).insert(id, (query.clone(), Arc::new(on)));
        // La pide una vez por proceso y la puede estar mirando mientras escucha: no se suelta.
        let name: &'static [u16] = Vec::leak(wide(&query));
        let request = Box::leak(Box::new(DNS_SERVICE_BROWSE_REQUEST {
            Version: DNS_QUERY_REQUEST_VERSION1.0 as u32,
            InterfaceIndex: 0,
            QueryName: PCWSTR(name.as_ptr()),
            Anonymous: DNS_SERVICE_BROWSE_REQUEST_0 { pBrowseCallback: Some(browsed) },
            pQueryContext: id as *mut c_void,
        }));
        let mut cancel = Box::new(DNS_SERVICE_CANCEL::default());
        let status = unsafe { DnsServiceBrowse(request, &mut *cancel) };
        if status != PENDING {
            lock(&BROWSERS).get_or_insert_with(HashMap::new).remove(&id);
            return None;
        }
        Some(Browser { id, cancel })
    }

    unsafe extern "system" fn browsed(status: u32, context: *const c_void, records: *const DNS_RECORDW) {
        let id = context as usize;
        let browser = lock(&BROWSERS).get_or_insert_with(HashMap::new).get(&id).cloned();
        if let Some((query, on)) = browser.filter(|_| status == 0) {
            // Con el anuncio suelen venir ya el puerto (SRV), lo que añade (TXT) y la dirección (A).
            let (mut pointers, mut places, mut extras, mut addresses) = (Vec::new(), HashMap::new(), HashMap::new(), HashMap::new());
            let mut record = records;
            while let Some(r) = record.as_ref() {
                let owner = text(r.pName).to_lowercase();
                if r.wType == DNS_TYPE_PTR.0 {
                    pointers.push((text(r.Data.PTR.pNameHost), r.dwTtl));
                } else if r.wType == DNS_TYPE_SRV.0 {
                    places.insert(owner, (text(r.Data.SRV.pNameTarget), r.Data.SRV.wPort));
                } else if r.wType == DNS_TYPE_TEXT.0 {
                    // Las cadenas siguen a la estructura, que solo declara la primera.
                    let strings = std::ptr::addr_of!((*record).Data.TXT.pStringArray).cast::<PWSTR>();
                    let pairs: Vec<(String, String)> = (0..r.Data.TXT.dwStringCount as usize)
                        .map(|n| {
                            let all = text(*strings.add(n));
                            let (key, value) = all.split_once('=').unwrap_or((&all, ""));
                            (key.to_owned(), value.to_owned())
                        })
                        .collect();
                    extras.insert(owner, pairs);
                } else if r.wType == DNS_TYPE_A.0 {
                    addresses.insert(owner, Ipv4Addr::from(r.Data.A.IpAddress.to_ne_bytes()).to_string());
                }
                record = r.pNext;
            }
            for (full, ttl) in pointers {
                let Some(name) = label(&full, &query) else { continue };
                let key = full.to_lowercase();
                // Sin vida por delante: se despide.
                if ttl == 0 {
                    on(Announce::Down(name));
                } else if let Some((host, port)) = places.get(&key) {
                    let address = addresses.get(&host.to_lowercase()).cloned();
                    let txt = extras.get(&key).cloned().unwrap_or_default();
                    on(Announce::Up(Found { name, host: host.clone(), address, port: *port, txt }));
                } else {
                    resolve(id, &full);
                }
            }
        }
        if !records.is_null() {
            DnsFree(Some(records.cast()), DnsFreeRecordList);
        }
    }

    /// Lo que Windows usa mientras contesta: se guarda hasta entonces.
    struct Asked {
        browser: usize,
        instance: String,
        request: DNS_SERVICE_RESOLVE_REQUEST,
        cancel: std::cell::UnsafeCell<DNS_SERVICE_CANCEL>,
        /// Adonde apunta `request.QueryName`.
        _name: Vec<u16>,
    }

    // Son punteros opacos y una cadena propia; Windows los usa desde sus hilos.
    unsafe impl Send for Asked {}
    unsafe impl Sync for Asked {}

    /// Pregunta dónde está esa instancia, si no se está preguntando ya.
    fn resolve(browser: usize, instance: &str) {
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let mut name = wide(instance);
        let request = DNS_SERVICE_RESOLVE_REQUEST {
            Version: DNS_QUERY_REQUEST_VERSION1.0 as u32,
            InterfaceIndex: 0,
            QueryName: PWSTR(name.as_mut_ptr()),
            pResolveCompletionCallback: Some(resolved),
            pQueryContext: id as *mut c_void,
        };
        let asked = Arc::new(Asked { browser, instance: instance.to_owned(), request, cancel: Default::default(), _name: name });
        {
            let mut pending = lock(&RESOLVES);
            let pending = pending.get_or_insert_with(HashMap::new);
            if pending.values().any(|a| a.browser == browser && a.instance == instance) {
                return;
            }
            pending.insert(id, asked.clone());
        }
        // Sin el candado: puede contestar antes de volver.
        if unsafe { DnsServiceResolve(&asked.request, asked.cancel.get()) } != PENDING {
            lock(&RESOLVES).get_or_insert_with(HashMap::new).remove(&id);
        }
    }

    unsafe extern "system" fn resolved(status: u32, context: *const c_void, instance: *const DNS_SERVICE_INSTANCE) {
        let asked = lock(&RESOLVES).get_or_insert_with(HashMap::new).remove(&(context as usize));
        let browser = asked.and_then(|a| lock(&BROWSERS).get_or_insert_with(HashMap::new).get(&a.browser).cloned());
        if let Some(i) = instance.as_ref() {
            if let Some((query, on)) = browser.filter(|_| status == 0) {
                if let Some(name) = label(&text(i.pszInstanceName), &query) {
                    let txt = (0..i.dwPropertyCount as usize)
                        .filter(|_| !i.keys.is_null() && !i.values.is_null())
                        .map(|n| (text(*i.keys.add(n)), text(*i.values.add(n))))
                        .collect();
                    let address = i.ip4Address.as_ref().map(|a| Ipv4Addr::from(a.to_ne_bytes()).to_string());
                    on(Announce::Up(Found { name, host: text(i.pszHostName), address, port: i.wPort, txt }));
                }
            }
            DnsServiceFreeInstance(instance);
        }
    }

    /// Un servicio anunciado por este equipo mientras viva (en las pruebas).
    pub struct Advert {
        id: usize,
        request: Box<DNS_SERVICE_REGISTER_REQUEST>,
        done: std::sync::mpsc::Receiver<u32>,
    }

    unsafe extern "system" fn registered(status: u32, context: *const c_void, instance: *const DNS_SERVICE_INSTANCE) {
        if let Some(tx) = lock(&ADVERTS).get_or_insert_with(HashMap::new).get(&(context as usize)) {
            let _ = tx.send(status);
        }
        if !instance.is_null() {
            DnsServiceFreeInstance(instance);
        }
    }

    /// `instance` es `Nombre._tipo._tcp.local`.
    pub fn advertise(instance: &str, host: &str, port: u16, txt: &[(&str, &str)]) -> Option<Advert> {
        let keys: Vec<Vec<u16>> = txt.iter().map(|(k, _)| wide(k)).collect();
        let values: Vec<Vec<u16>> = txt.iter().map(|(_, v)| wide(v)).collect();
        let keys_ptr: Vec<PCWSTR> = keys.iter().map(|k| PCWSTR(k.as_ptr())).collect();
        let values_ptr: Vec<PCWSTR> = values.iter().map(|v| PCWSTR(v.as_ptr())).collect();
        let (instance, host) = (wide(instance), wide(host));
        let built = unsafe {
            DnsServiceConstructInstance(PCWSTR(instance.as_ptr()), PCWSTR(host.as_ptr()), None, None, port, 0, 0, txt.len() as u32, keys_ptr.as_ptr(), values_ptr.as_ptr())
        };
        if built.is_null() {
            return None;
        }
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let (tx, done) = channel();
        lock(&ADVERTS).get_or_insert_with(HashMap::new).insert(id, tx);
        let request = Box::new(DNS_SERVICE_REGISTER_REQUEST {
            Version: DNS_QUERY_REQUEST_VERSION1.0 as u32,
            InterfaceIndex: 0,
            pServiceInstance: built,
            pRegisterCompletionCallback: Some(registered),
            pQueryContext: id as *mut c_void,
            hCredentials: Default::default(),
            unicastEnabled: false.into(),
        });
        let advert = Advert { id, request, done };
        let status = unsafe { DnsServiceRegister(&*advert.request, None) };
        (status as i32 == PENDING && advert.done.recv_timeout(Duration::from_secs(10)) == Ok(0)).then_some(advert)
    }

    impl Drop for Advert {
        fn drop(&mut self) {
            let status = unsafe { DnsServiceDeRegister(&*self.request, None) };
            let finished = status as i32 == PENDING && self.done.recv_timeout(Duration::from_secs(10)).is_ok();
            lock(&ADVERTS).get_or_insert_with(HashMap::new).remove(&self.id);
            // Si no ha contestado puede estar usándolo aún: mejor no soltarlo.
            if finished {
                unsafe { DnsServiceFreeInstance(self.request.pServiceInstance) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_nombre_de_una_instancia() {
        let of = |s: &str| label(s, "_sftp-ssh._tcp.local");
        assert_eq!(of("Luna en Pixel._sftp-ssh._tcp.local").as_deref(), Some("Luna en Pixel"));
        assert_eq!(of("Espa\\195\\177a\\.1._SFTP-SSH._tcp.local.").as_deref(), Some("España.1"));
        assert_eq!(of("nas._smb._tcp.local"), None);
        assert_eq!(of("_sftp-ssh._tcp.local"), None);
    }

    /// Anuncia un servidor de prueba (se ve un momento en la red local), lo encuentra, lo retira
    /// y ve que se va: `cargo test -p luna-platform descubrir -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore = "anuncia un servicio de prueba en la red local"]
    fn descubrir_de_verdad() {
        let name = format!("Prueba de Luna {} (se borra)", std::process::id());
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let _browser = browse("_sftp-ssh._tcp", move |a| {
            let _ = tx.lock().unwrap().send(a);
        })
        .expect("no se puede escuchar");
        let advert = advertise(&format!("{name}._sftp-ssh._tcp.local"), "luna-prueba.local", 2222, &[("user", "prueba"), ("luna", "1")]).expect("no se puede anunciar");
        let wait = |want: &dyn Fn(&Announce) -> bool, what: &str| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                let left = end.saturating_duration_since(std::time::Instant::now());
                let got = rx.recv_timeout(left).unwrap_or_else(|_| panic!("no llega: {what}"));
                eprintln!("{got:?}");
                if want(&got) {
                    return got;
                }
            }
        };
        let got = wait(&|a| matches!(a, Announce::Up(f) if f.name == name), "que aparezca");
        let Announce::Up(found) = got else { unreachable!() };
        assert_eq!(found.port, 2222);
        assert!(found.txt.iter().any(|(k, v)| k == "user" && v == "prueba"), "{found:?}");
        drop(advert);
        wait(&|a| matches!(a, Announce::Down(n) if *n == name), "que se vaya");
    }
}
