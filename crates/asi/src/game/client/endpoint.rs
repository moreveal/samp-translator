use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(PartialEq, Eq)]
pub(crate) struct Server {
    owner: usize,
    host: String,
    port: u16,
}

impl Server {
    pub(super) fn new(owner: usize, bytes: &[u8], port: u16) -> Option<Self> {
        let end = bytes.iter().position(|&b| b == 0)?;
        if end == 0 || port == 0 {
            return None;
        }
        let host = std::str::from_utf8(&bytes[..end])
            .ok()?
            .to_ascii_lowercase();
        Some(Self { owner, host, port })
    }
}

// Limit system lookups to full DNS names from the connection field. Never
// pass a malformed IP, a URL, a display name or a search suffix to Winsock.
fn hostname(host: &str) -> bool {
    let name = host.strip_suffix('.').unwrap_or(host);
    name.len() <= 253
        && name.contains('.')
        && name
            .rsplit('.')
            .next()
            .is_some_and(|s| s.bytes().any(|b| b.is_ascii_alphabetic()))
        && name.split('.').all(|s| {
            (1..=63).contains(&s.len())
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

// SA-MP uses IPv4. Resolver order alone cannot identify a server in a pool.
fn unique_ipv4(addrs: impl IntoIterator<Item = SocketAddr>) -> Option<Ipv4Addr> {
    let mut answer = None;
    for addr in addrs {
        if let IpAddr::V4(ip) = addr.ip().to_canonical() {
            if ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || answer.is_some_and(|old| old != ip)
            {
                return None;
            }
            answer = Some(ip);
        }
    }
    answer
}

type Reply = Receiver<Option<Ipv4Addr>>;

fn lookup(name: &str) -> Option<Reply> {
    let name = name.to_owned();
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("server-address".into())
        .spawn(move || {
            if let Ok(addrs) = (name.as_str(), 0).to_socket_addrs() {
                let _ = tx.send(unique_ipv4(addrs));
            }
        })
        .ok()?;
    Some(rx)
}

#[derive(Default)]
pub(crate) struct Resolver {
    server: Option<Server>,
    generation: usize,
    address: Option<SocketAddr>,
    pending: Option<(usize, Reply)>,
    attempts: u8,
    retry: Option<Instant>,
}

// Keep unresolved connections distinct too. A user can enable translation
// manually while a name is pending or has several addresses.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Connection {
    generation: usize,
    pub(crate) address: Option<SocketAddr>,
}

impl Connection {
    // Resolving a hostname can fill the address after chat has already arrived.
    pub(crate) fn same_session(self, previous: Self) -> bool {
        self.generation == previous.generation
    }
}

impl Resolver {
    pub(crate) fn connected(&self) -> bool { self.server.is_some() }

    pub(crate) fn connection(&mut self, server: Option<Server>) -> Connection {
        let address = self.poll(server, Instant::now(), lookup);
        Connection {
            generation: self.generation,
            address,
        }
    }

    fn poll(
        &mut self,
        server: Option<Server>,
        now: Instant,
        start: impl FnOnce(&str) -> Option<Reply>,
    ) -> Option<SocketAddr> {
        if self.server != server {
            self.generation = self.generation.wrapping_add(1);
            self.server = server;
            self.address = None;
            self.retry = None;
            self.attempts = 0;
            let s = self.server.as_ref()?;
            if let Ok(ip) = s.host.parse::<IpAddr>() {
                let ip = ip.to_canonical();
                if !ip.is_unspecified() {
                    self.address = Some(SocketAddr::new(ip, s.port));
                }
            } else if hostname(&s.host) {
                self.retry = Some(now);
            }
        }

        // At most one outstanding lookup, even through rapid A/B/A changes.
        // A late answer must never reactivate a previous connection's drafts.
        if let Some((generation, rx)) = &self.pending {
            let result = rx.try_recv();
            if result != Err(TryRecvError::Empty) {
                if *generation == self.generation {
                    let port = self.server.as_ref()?.port;
                    match result {
                        Ok(ip) => self.address = ip.map(|ip| SocketAddr::new(ip.into(), port)),
                        Err(_) if self.attempts < 2 => {
                            self.retry = Some(now + Duration::from_secs(2))
                        }
                        Err(_) => (),
                    }
                }
                self.pending = None;
            }
        }
        if self.pending.is_none() && self.retry.is_some_and(|time| now >= time) {
            self.retry = None;
            self.attempts += 1;
            let s = self.server.as_ref()?;
            self.pending = start(&s.host).map(|rx| (self.generation, rx));
        }
        self.address
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{preferences, view::MODES};
    use samp_text::Page;

    fn named(port: u16) -> Option<Server> {
        Server::new(1, b"Game.Example\0", port)
    }
    fn unexpected(_: &str) -> Option<Reply> {
        panic!("unexpected lookup")
    }

    #[test]
    fn late_dns_keeps_current_chat_but_a_new_connection_does_not() {
        let pending = Connection { generation: 1, address: None };
        let resolved = Connection {
            address: Some("192.0.2.1:7777".parse().unwrap()),
            ..pending
        };
        assert!(resolved != pending && resolved.same_session(pending));
        let reconnect = Connection { generation: 2, ..resolved };
        assert!(!reconnect.same_session(resolved));
    }

    #[test]
    fn reconnect_by_hostname_restores_the_numeric_profile() {
        let root = std::env::temp_dir().join(format!("st-hostname-{}", std::process::id()));
        let mut r = Resolver::default();
        let now = Instant::now();
        let a = r
            .poll(Server::new(1, b"192.0.2.1\0", 7777), now, unexpected)
            .unwrap();
        let first = r.generation;
        let mode = MODES.iter().position(|m| m.0 == "ru-sr").unwrap();
        let flags = 4975;
        preferences::store(&root, Some(a), mode, flags);
        preferences::remember(&root, a, Some(Page::Cp1251)).unwrap();
        let (tx, rx) = mpsc::channel();
        assert_eq!(
            r.poll(named(7777), now, |name| {
                assert_eq!(name, "game.example");
                Some(rx)
            }),
            None
        );
        tx.send(Some("192.0.2.1".parse().unwrap())).unwrap();
        let b = r.poll(named(7777), now, unexpected).unwrap();
        assert_ne!(first, r.generation);
        assert_eq!(a, b);
        assert_eq!(
            preferences::load(Some(&root), Some(b), (0, 47)),
            (mode, flags)
        );
        assert_eq!(
            preferences::detected(Some(&root), Some(b)),
            Some(Page::Cp1251)
        );
        for _ in 0..100 {
            assert_eq!(r.poll(named(7777), now, unexpected), Some(b));
        }
        let (tx, rx) = mpsc::channel();
        assert_eq!(r.poll(named(7778), now, |_| Some(rx)), None);
        tx.send(Some("192.0.2.1".parse().unwrap())).unwrap();
        let c = r.poll(named(7778), now, unexpected).unwrap();
        assert_eq!(c.port(), 7778);
        let (mode, fresh) = preferences::load(Some(&root), Some(c), (0, 47));
        assert_eq!(fresh & preferences::SOURCE, preferences::LEARNING);
        let features = crate::compat::Features::session(1, false);
        assert!(!features.select(mode, fresh).active);
        let (mode, detected) = preferences::resolve(mode, fresh, "fr").unwrap();
        assert!(features.select(mode, detected).active);
        assert_eq!(preferences::detected(Some(&root), Some(c)), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn late_answer_cannot_reactivate_an_old_connection() {
        let mut r = Resolver::default();
        let now = Instant::now();
        let (tx, rx) = mpsc::channel();
        assert_eq!(r.poll(named(7777), now, |_| Some(rx)), None);
        let direct = Server::new(2, b"::ffff:192.0.2.2\0", 7777);
        assert_eq!(
            r.poll(direct, now, unexpected).unwrap(),
            "192.0.2.2:7777".parse().unwrap()
        );
        assert_eq!(r.poll(None, now, unexpected), None);
        assert_eq!(r.poll(named(7777), now, unexpected), None);
        tx.send(Some("192.0.2.1".parse().unwrap())).unwrap();
        let (new_tx, new_rx) = mpsc::channel();
        assert_eq!(r.poll(named(7777), now, |_| Some(new_rx)), None);
        new_tx.send(Some("192.0.2.3".parse().unwrap())).unwrap();
        assert_eq!(
            r.poll(named(7777), now, unexpected).unwrap(),
            "192.0.2.3:7777".parse().unwrap()
        );
    }

    #[test]
    fn transient_failure_retries_once_and_ambiguous_names_stay_unresolved() {
        let mut r = Resolver::default();
        let now = Instant::now();
        let later = now + Duration::from_secs(3);
        assert_eq!(r.poll(named(7777), now, |_| Some(mpsc::channel().1)), None);
        assert_eq!(r.poll(named(7777), now, unexpected), None);
        let (tx, rx) = mpsc::channel();
        assert_eq!(r.poll(named(7777), later, |_| Some(rx)), None);
        let a = "192.0.2.1:0".parse().unwrap();
        let b = "192.0.2.2:0".parse().unwrap();
        assert_eq!(
            unique_ipv4([a, a, "[::1]:0".parse().unwrap()]),
            Some(Ipv4Addr::new(192, 0, 2, 1))
        );
        assert_eq!(unique_ipv4([a, b]), None);
        tx.send(unique_ipv4([a, b])).unwrap();
        assert_eq!(r.poll(named(7777), later, unexpected), None);
        assert_eq!(
            r.poll(named(7777), later + Duration::from_secs(60), unexpected),
            None
        );
        for bad in [
            "",
            "a..com",
            "example.com:7777",
            "bad host",
            "some.url/path",
            "255.0.12.999",
            "a.-b",
        ] {
            assert!(!hostname(bad));
        }
        assert!(Server::new(1, b"example.org", 7777).is_none());
        assert!(Server::new(1, b"example.org\0", 0).is_none());
    }
}
