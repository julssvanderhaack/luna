//! SFTP servers announced on the local network (DSC): what one long-lived
//! `avahi-browse -p -r -k _sftp-ssh._tcp` writes, line by line, made a list.
//! Starting the program is `luna_platform::remote`'s.

/// A server found on the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    /// `Luna en Pixel 8`: what tells one from another (DSC-06).
    pub name: String,
    /// IPv4.
    pub address: String,
    pub port: u16,
    /// From the TXT record; may be empty.
    pub user: String,
    /// Announced by Luna Android (DSC-05).
    pub luna: bool,
}

impl Service {
    /// DSC-07: `sftp://[user@]address[:port when it is not 22]/`.
    pub fn uri(&self) -> String {
        let user = if self.user.is_empty() { String::new() } else { format!("{}@", self.user) };
        let port = if self.port == 22 { String::new() } else { format!(":{}", self.port) };
        format!("sftp://{user}{}{port}/", self.address)
    }
}

/// DSC-03: `\DDD` (decimal) is that byte, `\x` is `x`; the result is UTF-8.
pub fn unescape(raw: &[u8]) -> String {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'\\' && i + 3 < raw.len() && raw[i + 1..=i + 3].iter().all(u8::is_ascii_digit) {
            let n = raw[i + 1..=i + 3].iter().fold(0u32, |n, d| n * 10 + u32::from(d - b'0'));
            out.push(n as u8);
            i += 4;
        } else if raw[i] == b'\\' && i + 1 < raw.len() {
            out.push(raw[i + 1]);
            i += 2;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The servers found so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Services {
    pub list: Vec<Service>,
}

impl Services {
    /// DSC-02 to 06: one line of `avahi-browse -p -r`. `true` when the list
    /// changed. `own_host` is this machine's name (DSC-04).
    pub fn feed(&mut self, line: &[u8], own_host: &str) -> bool {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let f: Vec<&[u8]> = line.split(|b| *b == b';').collect();
        if f.len() < 6 || f[2] != b"IPv4" {
            return false;
        }
        let name = unescape(f[3]);
        let known = self.list.iter().position(|s| s.name == name);
        if f[0] == b"-" {
            return match known {
                Some(i) => {
                    self.list.remove(i);
                    true
                }
                None => false,
            };
        }
        if f[0] != b"=" || f.len() < 9 {
            return false;
        }
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        if text(f[6]).eq_ignore_ascii_case(&format!("{own_host}.local")) {
            return false; // this machine's own sshd is not a place to go
        }
        let txt = text(&f[9..].join(&b';'));
        let user = txt
            .split("\"user=")
            .nth(1)
            .and_then(|rest| rest.split_once('"'))
            .map(|(u, _)| u.to_string())
            .unwrap_or_default();
        let found = Service {
            name,
            address: text(f[7]),
            port: text(f[8]).trim().parse().unwrap_or(0),
            user,
            luna: txt.contains("\"luna=1\""),
        };
        match known {
            Some(i) => {
                let old = &self.list[i];
                if old.address == found.address && old.port == found.port && old.user == found.user {
                    return false; // DSC-06: only when something that matters changed
                }
                self.list[i] = found;
            }
            None => self.list.push(found),
        }
        true
    }

    /// DSC-08: those not already mounted (a mount whose address has theirs).
    pub fn not_mounted<'a>(&'a self, mounted: &'a [String]) -> impl Iterator<Item = &'a Service> + 'a {
        self.list.iter().filter(move |s| !mounted.iter().any(|m| m.contains(&s.address)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIXEL: &[u8] = b"=;wlan0;IPv4;Luna\\032en\\032Pixel;_sftp-ssh._tcp;local;pixel.local;192.168.1.5;2222;\"luna=1\" \"user=julss\"";

    #[test]
    fn dsc_03_names_are_unescaped() {
        assert_eq!(unescape(b"Luna\\032en\\032Pixel"), "Luna en Pixel");
        assert_eq!(unescape(b"a\\.b\\\\c"), "a.b\\c");
        // Bytes of UTF-8, each as \DDD.
        assert_eq!(unescape(b"Espa\\195\\177a"), "España");
        assert_eq!(unescape(b"fin\\"), "fin\\");
    }

    #[test]
    fn dsc_02_05_07_a_resolved_line() {
        let mut s = Services::default();
        assert!(s.feed(PIXEL, "articuno"));
        let found = &s.list[0];
        assert_eq!(found.name, "Luna en Pixel");
        assert_eq!(
            (found.address.as_str(), found.port, found.user.as_str(), found.luna),
            ("192.168.1.5", 2222, "julss", true)
        );
        assert_eq!(found.uri(), "sftp://julss@192.168.1.5:2222/");
        // DSC-07: no port when it is 22, no user when there is none.
        let plain = Service {
            name: "nas".into(),
            address: "10.0.0.2".into(),
            port: 22,
            user: String::new(),
            luna: false,
        };
        assert_eq!(plain.uri(), "sftp://10.0.0.2/");
    }

    #[test]
    fn dsc_02_what_is_ignored() {
        let mut s = Services::default();
        // IPv6, a «+» (not resolved yet), too short, a resolved one too short.
        assert!(!s.feed(b"=;wlan0;IPv6;nas;_sftp-ssh._tcp;local;nas.local;fe80::1;22;", "x"));
        assert!(!s.feed(b"+;wlan0;IPv4;nas;_sftp-ssh._tcp;local", "x"));
        assert!(!s.feed(b"=;wlan0;IPv4;nas", "x"));
        assert!(!s.feed(b"=;wlan0;IPv4;nas;_sftp-ssh._tcp;local;nas.local", "x"));
        assert!(!s.feed(b"", "x"));
        assert!(s.list.is_empty());
    }

    #[test]
    fn dsc_02_06_it_changes_and_goes() {
        let mut s = Services::default();
        assert!(s.feed(PIXEL, "x"));
        // The same again (another interface, say): nothing to tell.
        assert!(!s.feed(PIXEL, "x"));
        // Only the TXT changed, not the user: nothing.
        let other_txt = b"=;eth0;IPv4;Luna\\032en\\032Pixel;_sftp-ssh._tcp;local;pixel.local;192.168.1.5;2222;\"luna=1\" \"user=julss\" \"v=2\"";
        assert!(!s.feed(other_txt, "x"));
        // A new address is told.
        let moved = b"=;wlan0;IPv4;Luna\\032en\\032Pixel;_sftp-ssh._tcp;local;pixel.local;192.168.1.9;2222;\"luna=1\" \"user=julss\"";
        assert!(s.feed(moved, "x"));
        assert_eq!(s.list.len(), 1);
        assert_eq!(s.list[0].address, "192.168.1.9");
        // «-» takes it away, by name; an unknown one changes nothing.
        assert!(!s.feed(b"-;wlan0;IPv4;otro;_sftp-ssh._tcp;local", "x"));
        assert!(s.feed(b"-;wlan0;IPv4;Luna\\032en\\032Pixel;_sftp-ssh._tcp;local\n", "x"));
        assert!(s.list.is_empty());
    }

    #[test]
    fn dsc_04_this_machine_is_left_out() {
        let mut s = Services::default();
        let own = b"=;eth0;IPv4;Articuno;_sftp-ssh._tcp;local;ARTICUNO.local;10.0.0.1;22;";
        assert!(!s.feed(own, "articuno"));
        assert!(s.feed(own, "otro"));
        assert!(!s.list[0].luna);
        assert_eq!(s.list[0].user, "");
    }

    #[test]
    fn dsc_08_those_already_mounted_are_not_shown() {
        let mut s = Services::default();
        s.feed(PIXEL, "x");
        s.feed(b"=;eth0;IPv4;nas;_sftp-ssh._tcp;local;nas.local;10.0.0.2;22;", "x");
        let mounted = vec!["sftp://julss@192.168.1.5:2222/".to_string()];
        let names: Vec<&str> = s.not_mounted(&mounted).map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["nas"]);
    }
}
