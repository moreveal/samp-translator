use super::*;
#[test]
fn chat_prefix_requires_a_player_row_and_stops_at_the_first_nul() {
    let mut line = [0; SIZE];
    line[32..36].copy_from_slice(b"Taxi");
    line[4..14].copy_from_slice(b"Kim:\0stale");
    for kind in [4, 8] {
        line[240] = kind;
        assert!(parse(&line)[0].prefix.is_empty());
    }
    line[240] = 2;
    assert_eq!(parse(&line)[0].prefix, b"Kim:");
    line[4] = 0;
    assert!(parse(&line)[0].prefix.is_empty());
}

#[test]
fn chat_storage_boundaries() {
    for size in [143, 144, 145] {
        let mut line = [0; SIZE];
        line[240] = 2;
        line[4..32].fill(b'P');
        line[32..32 + size].fill(b'x');
        let row = parse(&line).pop().unwrap();
        assert_eq!(row.body.len(), size.min(144));
        assert_eq!(row.prefix.len(), 28);
    }
}
#[test]
fn snapshot() {
    let mut line = [0; SIZE];
    line[240] = 2;
    line[4..7].copy_from_slice(b"Kim");
    line[32..36].copy_from_slice(b"Taxi");
    line[244] = 255;
    let row = parse(&line).pop().unwrap();
    assert_eq!(row.body, b"Taxi");
    assert_eq!(row.prefix, b"Kim");
    assert_eq!(row.color, 255);
    line[240] = 0;
    assert!(parse(&line).is_empty());
}
#[cfg(target_pointer_width = "32")]
#[test]
fn r3_endpoint_tracks_host_port_and_owner() {
    let mut profile = PROFILES[1];
    let mut net = [0u8; 600];
    let offset = profile.net.1;
    net[offset..offset + 9].copy_from_slice(b"192.0.2.1");
    net[offset + 517..offset + 521].copy_from_slice(&7777u32.to_le_bytes());
    let slot = std::cell::Cell::new(net.as_ptr() as usize);
    profile.net.0 = profile.globals[0];
    let client = Client { chat_slot: slot.as_ptr() as usize, profile };
    let mut resolver = Resolver::default();
    let first = resolver.connection(client.server());
    assert_eq!(first.address.unwrap(), "192.0.2.1:7777".parse().unwrap());
    let mut next = net;
    slot.set(next.as_ptr() as usize);
    let second = resolver.connection(client.server());
    assert!(first != second);
    assert_eq!(first.address, second.address);
    next[offset..offset + 12].copy_from_slice(b"game.example");
    assert!(client.server() == Server::new(slot.get(), b"game.example\0", 7777));
    next[offset + 517..offset + 521].fill(0);
    assert!(client.server().is_none());
    slot.set(0);
    assert!(client.server().is_none());
}

#[cfg(target_pointer_width = "32")]
#[test]
fn simulated_r3_reconnect() {
    let mut chat = vec![0u8; START + SIZE * KEEP];
    chat[0] = 10;
    let last = chat.len() - SIZE;
    chat[last + 240] = 4;
    let market = include_bytes!("../../../../samp-text/tests/fixtures/market.cp1251");
    chat[last + 32..last + 32 + market.len()].copy_from_slice(market);
    let slot = std::cell::Cell::new(chat.as_ptr() as usize);
    let source = Client { chat_slot: slot.as_ptr() as usize, profile: PROFILES[1] };
    for _ in 0..20 {
        let entries = source.rows(0).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, market);
        slot.set(0);
        assert!(source.rows(0).is_none());
        slot.set(chat.as_ptr() as usize);
    }
    chat[0] = 0;
    assert!(source.rows(0).is_none());
    let (rows, hidden) = source.presentation_rows(0).unwrap();
    assert!(hidden);
    assert_eq!(rows[0].body, market);
    chat[last + 240] = 99;
    assert!(source.presentation_rows(0).is_none());
    chat[last + 240] = 4;
    chat[last + 32..last + 176].fill(b'x');
    assert!(source.presentation_rows(0).is_none());
}

#[cfg(test)]
mod startup_tests {
    use crate::{client::{self, ChatSource}, wait_for_session};
    use std::time::Duration;
    use std::cell::Cell;

    struct DelayedChat(Cell<usize>);

    impl ChatSource for DelayedChat {
        fn rows(&self, _: usize) -> Option<Vec<client::Row>> {
            (self.0.get() >= 900).then(Vec::new)
        }
    }

    #[test]
    fn chat_can_become_ready_after_three_minutes() {
        let chat = DelayedChat(Cell::new(0));
        wait_for_session(&chat, |delay| {
            assert_eq!(delay, Duration::from_millis(200));
            assert!(chat.0.get() < 900);
            chat.0.set(chat.0.get() + 1);
        });
        assert_eq!(chat.0.get(), 900);
    }

    #[test]
    fn connection_can_start_session_without_readable_chat() {
        struct Connected;
        impl ChatSource for Connected {
            fn rows(&self, _: usize) -> Option<Vec<client::Row>> { None }
            fn server(&self) -> Option<client::Server> {
                client::Server::new(1, b"127.0.0.1\0", 7777)
            }
        }
        wait_for_session(&Connected, |_| panic!("connection was already available"));
    }
}
