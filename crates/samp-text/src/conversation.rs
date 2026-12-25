//! Short-lived incoming speech for a backend that can condition a single
//! answer on separate source turns. An ordinary chat row has no identity.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const SPEAKERS: usize = 32;
const HISTORY: usize = 3;
const TTL: Duration = Duration::from_secs(12);

/// All fields must come from the client. A display slot, prefix, name or
/// structural match cannot supply any of these values.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub struct Identity {
    pub speaker: u32,
    pub generation: u64,
    pub channel: u32,
}

/// Include this scope in addition to the current source in a contextual
/// engine's request and cache. No message bytes are used as an identity.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub struct Scope {
    session: u64,
    route: u32,
    identity: Identity,
    previous_turn: u64,
}

struct Recent {
    identity: Identity,
    turns: VecDeque<(Instant, u64, String)>,
}

/// Own one instance per connection. Call begin once when a new message is
/// admitted. Redraws and retries must never count as additional messages.
#[derive(Default)]
pub struct History {
    session: u64,
    route: u32,
    sequence: u64,
    speakers: VecDeque<Recent>,
}

pub struct Turn<'a> {
    pub current: &'a str,
    pub previous: Vec<&'a str>,
    pub scope: Option<Scope>,
}

impl<'a> Turn<'a> {
    pub fn isolated(current: &'a str) -> Self {
        Self {
            current,
            previous: Vec::new(),
            scope: None,
        }
    }
}

impl History {
    pub fn reset(&mut self, session: u64, route: u32) {
        self.speakers.clear();
        self.session = session;
        self.route = route;
    }

    pub fn expire(&mut self, now: Instant) {
        self.speakers.retain_mut(|speaker| {
            speaker
                .turns
                .retain(|(at, _, _)| now.saturating_duration_since(*at) < TTL);
            !speaker.turns.is_empty()
        });
    }

    pub fn begin<'a>(
        &'a mut self,
        now: Instant,
        identity: Option<Identity>,
        current: &'a str,
        supported: bool,
    ) -> Turn<'a> {
        if !supported {
            self.speakers.clear();
            return Turn::isolated(current);
        }
        self.expire(now);
        let Some(id) = identity else {
            // An unscoped event could be the first event in a different
            // channel. Do not bridge that gap with previous evidence.
            self.speakers.clear();
            return Turn::isolated(current);
        };
        let mut lane = self
            .speakers
            .iter()
            .position(|lane| lane.identity.speaker == id.speaker)
            .and_then(|index| self.speakers.remove(index))
            .filter(|lane| lane.identity == id)
            .unwrap_or_else(|| Recent {
                identity: id,
                turns: VecDeque::new(),
            });
        if current.len() > 1024
            || current.trim().is_empty()
            || current.trim_start().starts_with('/')
            || current.chars().any(char::is_control)
        {
            return Turn::isolated(current);
        }
        if self.speakers.len() == SPEAKERS {
            self.speakers.pop_front();
        }
        self.sequence = self.sequence.wrapping_add(1);
        lane.turns
            .push_back((now, self.sequence, current.to_owned()));
        if lane.turns.len() > HISTORY + 1 {
            lane.turns.pop_front();
        }
        self.speakers.push_back(lane);
        let history = &self.speakers.back().unwrap().turns;
        let previous = history
            .iter()
            .take(history.len() - 1)
            .map(|(_, _, text)| text.as_str())
            .collect();
        let scope = history.iter().rev().nth(1).map(|(_, revision, _)| Scope {
            session: self.session,
            route: self.route,
            identity: id,
            previous_turn: *revision,
        });
        Turn {
            current,
            previous,
            scope,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_speakers_and_stale_identity() {
        let a = Identity {
            speaker: 7,
            generation: 1,
            channel: 2,
        };
        let b = Identity { speaker: 8, ..a };
        let now = Instant::now();
        let mut h = History::default();
        h.reset(1, 2);
        h.begin(now, Some(a), "I left my key.", true);
        h.begin(now, Some(b), "I left my car.", true);
        let first = h.begin(now, Some(a), "I found it.", true);
        assert_eq!(first.previous, ["I left my key."]);
        let key = first.scope.unwrap();
        let second = h.begin(now, Some(b), "I found it.", true);
        assert_eq!(second.previous, ["I left my car."]);
        assert!(second.scope.unwrap() != key);
        let changed = Identity { channel: 3, ..a };
        let reused = Identity { generation: 2, ..a };
        for id in [changed, a, reused] {
            assert!(h.begin(now, Some(id), "Same", true).scope.is_none());
        }
        assert!(h.begin(now, None, "Same", true).scope.is_none());
        h.reset(2, 2);
        assert!(h.begin(now, Some(b), "Same", true).scope.is_none());
        h.reset(2, 3);
        assert!(h.begin(now, Some(b), "Same", true).scope.is_none());
        assert!(h.begin(now + TTL, Some(b), "Same", true).scope.is_none());
        assert!(h.begin(now + TTL, Some(b), "Same", false).scope.is_none());
        assert!(h.speakers.is_empty());
    }

    #[test]
    fn conversation_storage_is_bounded() {
        let mut h = History::default();
        let now = Instant::now();
        for speaker in 0..64 {
            let id = Identity {
                speaker,
                generation: 1,
                channel: 1,
            };
            for n in 0..8 {
                let turn = h.begin(now, Some(id), "Still here", true);
                assert_eq!(turn.previous.len(), n.min(HISTORY));
            }
        }
        assert_eq!(h.speakers.len(), SPEAKERS);
        h.expire(now + TTL);
        assert!(h.speakers.is_empty());
    }
}
