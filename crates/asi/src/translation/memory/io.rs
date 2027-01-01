//! One worker per active server. Keep one decoded partition and a bounded
//! journal. Observations carry their original time across delayed writes.
use super::{
    Command, Update,
    book::{Book, Key},
    disk,
};
use std::{
    io::ErrorKind,
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FIRST: Duration = Duration::from_secs(2);
const PERIOD: Duration = Duration::from_secs(30);
const PENDING: usize = 1 << 20;
const HOT: usize = 128 << 10;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn part(key: &Key) -> u8 {
    key[0] & (disk::PARTS - 1)
}

struct Change {
    key: Key,
    value: Option<Box<str>>,
    source: Box<str>,
    time: u64,
}

#[derive(Default)]
struct Journal {
    changes: [Vec<Change>; disk::PARTS as usize],
    bytes: usize,
    deadline: Option<Instant>,
}

struct Worker {
    dir: PathBuf,
    tx: SyncSender<Update>,
    enabled: bool,
    error: bool,
    damaged: u16,
    delay: Duration,
    pending: Journal,
    // At most one partition stays resident between cold lookups.
    recent: Option<(u8, Book)>,
}

impl Worker {
    fn new(dir: PathBuf, tx: SyncSender<Update>) -> Self {
        let enabled = disk::enabled(&dir);
        Self {
            dir,
            tx,
            error: enabled.is_err(),
            damaged: 0,
            enabled: enabled.unwrap_or(false),
            delay: FIRST,
            pending: Journal::default(),
            recent: None,
        }
    }

    fn open(&mut self, id: u8) -> Option<Book> {
        if self.recent.as_ref().is_some_and(|(part, _)| *part == id) {
            return self.recent.take().map(|(_, book)| book);
        }
        self.recent = None;
        let mut book = match disk::load(&self.dir, id) {
            Ok(raw) => Book::restore(&raw, now()),
            Err(e) if e.kind() == ErrorKind::InvalidData => None,
            Err(_) => {
                // A temporary access failure must not overwrite an existing snapshot.
                self.error = true;
                return None;
            }
        }
        .unwrap_or_else(|| {
            self.damaged |= 1 << id;
            Book::default()
        });
        for change in &self.pending.changes[id as usize] {
            Self::apply(&mut book, change);
        }
        Some(book)
    }

    fn apply(book: &mut Book, change: &Change) {
        if let Some(value) = &change.value {
            book.record_pair(change.key, &change.source, value, change.time);
        } else if !change.source.is_empty() {
            book.attach(change.key, &change.source);
        } else {
            book.remove(&change.key);
        }
    }

    fn index(&self, id: u8, book: &Book) {
        let _ = self.tx.send(Update::Index {
            part: id,
            keys: book.index().collect(),
            missing: book
                .entries()
                .filter_map(|(k, src, _)| src.is_empty().then_some(k))
                .collect(),
            hot: book.hot(HOT),
        });
    }

    fn stats(&mut self) {
        let (here, total) = disk::usage(&self.dir).unwrap_or_else(|_| {
            self.error = true;
            (0, 0)
        });
        let _ = self.tx.send(Update::Stats {
            enabled: self.enabled,
            assisted: disk::assisted(&self.dir).unwrap_or(false),
            here,
            total,
            error: self.error || self.damaged != 0,
        });
        self.error = false;
    }

    fn initialize(&mut self) {
        if self.enabled {
            for id in 0..disk::PARTS {
                let book = self.open(id).unwrap_or_default();
                self.index(id, &book);
            }
        }
        self.stats();
    }

    fn control(&mut self, action: u32) {
        let _ = self.tx.send(Update::Reset);
        self.recent = None;
        self.damaged = 0;
        match action {
            5 | 6 => {
                self.error = disk::set_assisted(&self.dir, action == 5).is_err();
                self.initialize();
            }
            1 | 2 => {
                let enable = action == 1;
                self.error = disk::set_enabled(&self.dir, enable).is_err();
                self.enabled = enable && !self.error;
                if !self.enabled {
                    self.pending = Journal::default();
                }
                self.delay = FIRST;
                self.initialize();
            }
            3 | 4 => {
                self.pending = Journal::default();
                self.delay = FIRST;
                self.error = disk::clear(&self.dir, action == 4).is_err();
                self.stats();
            }
            _ => {
                self.error = true;
                self.initialize();
            }
        }
    }

    fn record(&mut self, key: Key, source: String, value: Option<String>) {
        if !self.enabled {
            return;
        }
        let bytes = value
            .as_ref()
            .map_or(0, String::len)
            .saturating_add(128 + source.len());
        if bytes > PENDING {
            return;
        }
        if self.pending.bytes + bytes > PENDING {
            self.flush();
            if self.pending.bytes + bytes > PENDING {
                self.error = true;
                return;
            }
        }
        let change = Change {
            key,
            value: value.map(String::into_boxed_str),
            source: source.into_boxed_str(),
            time: now(),
        };
        let id = part(&key);
        if let Some((loaded, book)) = &mut self.recent
            && *loaded == id
        {
            Self::apply(book, &change);
        }
        if change.value.is_none() && change.source.is_empty() {
            self.pending.deadline = Some(Instant::now());
        }
        self.pending.changes[id as usize].push(change);
        self.pending.bytes += bytes;
        self.pending
            .deadline
            .get_or_insert_with(|| Instant::now() + self.delay);
    }

    fn read(&mut self, key: Key) {
        let id = part(&key);
        let value = if self.enabled
            && let Some(mut book) = self.open(id)
        {
            let value = book.get(&key, now()).map(str::to_owned);
            self.recent = Some((id, book));
            value
        } else {
            None
        };
        let _ = self.tx.send(Update::Read(key, value));
    }

    fn flush(&mut self) {
        if self.pending.bytes == 0 {
            return;
        }
        for id in 0..disk::PARTS {
            if self.pending.changes[id as usize].is_empty() {
                continue;
            }
            let Some(book) = self.open(id) else { continue };
            if disk::save(&self.dir, id, &book.encode()).is_err() {
                self.error = true;
                continue;
            }
            self.damaged &= !(1 << id);
            self.index(id, &book);
            for change in self.pending.changes[id as usize].drain(..) {
                self.pending.bytes -=
                    change.value.as_ref().map_or(0, |v| v.len()) + change.source.len() + 128;
            }
        }
        // Keep only failed partitions for retry. Never spin on a locked file.
        self.pending.deadline = (self.pending.bytes != 0).then(|| Instant::now() + PERIOD);
        self.delay = PERIOD;
        self.error |= disk::prune(&self.dir).is_err();
        self.stats();
    }
}

pub(super) fn run(dir: PathBuf, rx: Receiver<Command>, tx: SyncSender<Update>) {
    let mut worker = Worker::new(dir, tx);
    worker.initialize();
    loop {
        let msg = if let Some(deadline) = worker.pending.deadline {
            // A busy receiver must still reach a scheduled checkpoint.
            let wait = deadline.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                worker.flush();
                continue;
            }
            rx.recv_timeout(wait)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match msg {
            Ok(Command::Browse(request)) => {
                let mut result = Vec::new();
                let mut offset = request.offset;
                if worker.enabled {
                    for id in 0..disk::PARTS {
                        if let Some(book) = worker.open(id) {
                            for (key, source, value) in book.entries() {
                                if request.accepts(&key, source, value) {
                                    if offset > 0 {
                                        offset -= 1;
                                        continue;
                                    }
                                    result.push(request.row(key, source, value));
                                    if result.len() > super::browser::LIMIT {
                                        break;
                                    }
                                }
                            }
                        }
                        if result.len() > super::browser::LIMIT {
                            break;
                        }
                    }
                }
                request.finish(result);
            }
            Ok(Command::Read(key)) => worker.read(key),
            Ok(Command::Record(key, source, text)) => worker.record(key, source, Some(text)),
            Ok(Command::Attach(key, source)) => {
                if !source.is_empty() {
                    worker.record(key, source, None)
                }
            }
            Ok(Command::Remove(key)) => worker.record(key, String::new(), None),
            Ok(Command::Control(action)) => worker.control(action),
            Err(RecvTimeoutError::Timeout) => worker.flush(),
            Err(RecvTimeoutError::Disconnected) => {
                worker.flush();
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::Path,
        sync::mpsc::{channel, sync_channel},
    };

    // Keep this deterministic by preloading commands and closing the input.
    fn process(dir: &Path, commands: impl IntoIterator<Item = Command>) -> Vec<Update> {
        let (send, input) = channel();
        let (tx, updates) = sync_channel(128);
        for command in commands {
            assert!(send.send(command).is_ok());
        }
        drop(send);
        run(dir.to_owned(), input, tx);
        updates.into_iter().collect()
    }

    fn seed(dir: &Path, key: Key) {
        let mut book = Book::default();
        let time = now();
        for seen in [time - 30, time - 15, time] {
            assert!(book.record(key, "stored", seen));
        }
        disk::save(dir, part(&key), &book.encode()).unwrap();
    }

    #[test]
    fn disabled_server_discards_changes_and_clear_keeps_opt_out() {
        let [a, b] = disk::test_dirs();
        let key = [47; 32];
        seed(&a, key);
        seed(&b, key);
        let updates = process(
            &a,
            [
                Command::Record([2; 32], String::new(), "pending".into()),
                Command::Control(2),
                Command::Read(key),
            ],
        );
        assert!(matches!(
            updates.as_slice(),
            [
                ..,
                Update::Reset,
                Update::Stats {
                    enabled: false,
                    error: false,
                    ..
                },
                Update::Read(_, None)
            ]
        ));
        assert!(disk::load(&a, 2).unwrap().is_empty());
        assert!(!disk::enabled(&a).unwrap());
        assert!(disk::enabled(&b).unwrap());
        let updates = process(&a, [Command::Control(3)]);
        assert!(matches!(
            updates.as_slice(),
            [
                Update::Stats { enabled: false, .. },
                Update::Reset,
                Update::Stats {
                    enabled: false,
                    here: 0,
                    ..
                }
            ]
        ));
        assert!(!disk::enabled(&a).unwrap());
        assert!(!disk::load(&b, 15).unwrap().is_empty());
        process(
            &a,
            [
                Command::Control(1),
                Command::Record(key, String::new(), "pending".into()),
                Command::Control(4),
            ],
        );
        assert!(disk::enabled(&a).unwrap());
        assert_eq!(disk::usage(&a).unwrap(), (0, 0));
    }

    #[test]
    fn failed_checkpoint_retries_in_the_same_session() {
        let [dir, _] = disk::test_dirs();
        let (tx, _rx) = sync_channel(16);
        let mut worker = Worker::new(dir.clone(), tx);
        let key = [49; 32];
        seed(&dir, key);
        let path = std::fs::read_dir(&dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        use std::os::windows::fs::OpenOptionsExt;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap();
        worker.record(key, String::new(), Some("corrected".into()));
        worker.flush();
        assert!(worker.pending.bytes > 0);
        drop(lock);
        worker.flush();
        assert_eq!(worker.pending.bytes, 0);
        let mut restored = Book::restore(&disk::load(&dir, part(&key)).unwrap(), now()).unwrap();
        assert_eq!(restored.get(&key, now()), Some("corrected"));
    }

    #[test]
    fn corrupted_partition_isolated_and_healed_on_disconnect() {
        let [dir, _] = disk::test_dirs();
        let key = [49; 32];
        seed(&dir, key);
        disk::save(&dir, 2, b"damaged").unwrap();
        let updates = process(
            &dir,
            [
                Command::Read(key),
                Command::Remove(key),
                Command::Read(key),
                Command::Record([2; 32], String::new(), "new".into()),
            ],
        );
        assert_eq!(part(&key), 1);
        assert!(
            matches!(&updates[1],Update::Index{part:1,keys,hot,..} if keys==&[key] && hot.len()==1)
        );
        assert!(matches!(
            updates[16],
            Update::Stats {
                enabled: true,
                error: true,
                ..
            }
        ));
        assert!(matches!(&updates[17],Update::Read(k,Some(text)) if k==&key && text=="stored"));
        assert!(
            updates[18..]
                .iter()
                .any(|u| matches!(u, Update::Read(k,None) if *k==key))
        );
        assert!(matches!(
            updates.last(),
            Some(Update::Stats {
                enabled: true,
                error: false,
                ..
            })
        ));
        let mut restored = Book::restore(&disk::load(&dir, 1).unwrap(), now()).unwrap();
        assert_eq!(restored.get(&key, now()), None);
        assert!(Book::restore(&disk::load(&dir, 2).unwrap(), now()).is_some());
        disk::clear(&dir, false).unwrap();
    }
}
