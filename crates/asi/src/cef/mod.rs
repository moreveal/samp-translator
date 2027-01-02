mod discovery;
mod in_process;
mod return_bridge;
mod transport;
use crate::{pipeline, service::Service};
use samp_text::{Document, Page};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
#[derive(Clone)]
struct Job {
    browser: u32,
    document: String,
    epoch: u32,
    id: u32,
    revision: u32,
    text: Arc<str>,
    view: Option<Arc<Document>>,
}
struct Browser {
    stage: usize,
    document: String,
    last: Instant,
    replies: VecDeque<Value>,
}
struct Hub {
    enabled: bool,
    collect: bool,
    epoch: u32,
    browsers: HashMap<u32, Browser>,
    pending: VecDeque<Job>,
}
static DOM_STAGES: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| include_str!("dom.js").split("// @stage").collect());
static HUB: LazyLock<Mutex<Hub>> = LazyLock::new(|| {
    Mutex::new(Hub {
        enabled: false,
        collect: false,
        epoch: 0,
        browsers: HashMap::new(),
        pending: VecDeque::new(),
    })
});
pub(crate) fn start(root: &std::path::Path) {
    use std::io::Write;
    use windows_sys::Win32::System::{
        ProcessStatus::K32EnumProcessModules, Threading::GetCurrentProcess,
    };
    let log = root.join("startup.log");
    let _ = std::thread::Builder::new().spawn(move || {
        // Browser libraries can appear after the first native frame. Retry
        // only the cheap export lookup. The external adapter attaches once.
        let mut external = None;
        let mut previous = "";
        for wait in [1, 1, 2, 4, 8, 15, 30] {
            std::thread::sleep(Duration::from_secs(wait));
            let mut modules = [0usize; 512];
            let capacity = std::mem::size_of_val(&modules) as u32;
            let mut bytes = 0;
            let ok = unsafe {
                K32EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr().cast(), capacity, &mut bytes)
            };
            let result = if ok == 0 || bytes > capacity {
                Err("incomplete module list")
            } else {
                let loaded = &modules[..bytes as usize / size_of::<usize>()];
                external.get_or_insert_with(|| unsafe { transport::install(loaded) });
                unsafe { in_process::install(loaded) }
            };
            let label = result.err().unwrap_or("attached, waiting for browser");
            if label != previous {
                if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(&log) {
                    let host = external.map_or("pending", |outcome| outcome.err().unwrap_or("active"));
                    let _ = writeln!(file, "CEF external: {host}. In-process: {label}.");
                }
                previous = label;
            }
            if result.is_ok() {
                unsafe { in_process::run(&log) };
                return;
            }
        }
    });
}
pub(crate) fn configure(enabled: bool) {
    let epoch = crate::surfaces::cef_epoch();
    let collect = crate::dictionary::listening() || crate::surfaces::observations::listening();
    if let Ok(mut hub) = HUB.lock() {
        if hub.enabled != enabled || hub.epoch != epoch || hub.collect != collect {
            hub.enabled = enabled;
            hub.collect = collect;
            hub.epoch = epoch;
            hub.pending.clear();
            for browser in hub.browsers.values_mut() {
                browser.replies.clear();
                browser.stage = 0;
                browser.last = Instant::now() - Duration::from_secs(2);
            }
        }
    }
}
fn closed(browser: u32) {
    if let Ok(mut hub) = HUB.lock() {
        hub.browsers.remove(&browser);
        hub.pending.retain(|job| job.browser != browser);
    }
}
fn script(browser: u32) -> Option<String> {
    script_for(browser, true, "").map(|command| command.js)
}
struct Command {
    js: String,
    bootstrap: bool,
}

fn script_for(browser: u32, external: bool, bridge: &str) -> Option<Command> {
    let mut hub = HUB.try_lock().ok()?;
    let enabled = hub.enabled;
    let collect = hub.collect;
    let epoch = hub.epoch;
    if hub.browsers.len() >= 32 && !hub.browsers.contains_key(&browser) {
        return None;
    }
    let entry = hub.browsers.entry(browser).or_insert_with(|| Browser {
        stage: 0,
        document: String::new(),
        last: Instant::now() - Duration::from_secs(2),
        replies: VecDeque::new(),
    });
    let bootstrap = entry.replies.is_empty();
    next_command(entry, enabled, collect, epoch, external, bridge).map(|js| Command { js, bootstrap })
}

fn next_command(
    entry: &mut Browser,
    enabled: bool,
    collect: bool,
    epoch: u32,
    external: bool,
    bridge: &str,
) -> Option<String> {
    // Replies are already bound to the document, epoch and node revision.
    // Do not block them behind another periodic bootstrap.
    if !entry.replies.is_empty() {
        let mut command = String::new();
        let limit = if external { 1024 } else { 32768 };
        for _ in 0..32 {
            let Some(reply) = entry.replies.front() else {
                break;
            };
            let call = format!("window[Symbol.for('samp.translator.dom.v1')]?.apply({reply});");
            if !command.is_empty() && command.len() + call.len() > limit {
                break;
            }
            command.push_str(&call);
            entry.replies.pop_front();
        }
        return Some(command);
    }
    if entry.stage == 0 && entry.last.elapsed() < Duration::from_secs(1) {
        return None;
    }
    // Mode 1 collects commands only. Mode 2 observes visible language samples as well.
    let collect_only = if enabled || !collect { 0 }
        else if crate::surfaces::observations::listening() { 2 } else { 1 };
    let config =
        json!({"enabled":enabled || collect,"collectOnly":collect_only,
            "epoch":epoch,"external":external,"bridge":bridge}).to_string();
    // The external host has a per-command parser deadline. In-process CEF
    // executes standard JS directly and can install all stages in one poll.
    if !external {
        entry.last = Instant::now();
        return Some(include_str!("dom.js").replace("__CEF_CONFIG__", &config));
    }
    let command = DOM_STAGES.get(entry.stage)?;
    entry.stage += 1;
    if entry.stage == DOM_STAGES.len() {
        entry.stage = 0;
        entry.last = Instant::now();
    }
    Some(command.replace("__CEF_CONFIG__", &config))
}
fn receive(owner: usize, payload: &str) -> bool {
    if payload.len() > 32768 {
        return false;
    }
    if !unsafe { transport::readable(owner, 4) } {
        return false;
    }
    let browser = unsafe { std::ptr::read(owner as *const u32) };
    receive_browser(browser, payload)
}
fn receive_browser(browser: u32, payload: &str) -> bool {
    if payload.len() > 32768 {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(payload) else {
        return false;
    };
    if value["version"].as_u64() != Some(1) {
        return false;
    }
    let Some(epoch) = value["epoch"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
        return false;
    };
    let Some(document) = value["document"].as_str().filter(|v| v.len() <= 128) else {
        return false;
    };
    let Some(nodes) = value["nodes"].as_array().filter(|v| v.len() <= 32) else {
        return false;
    };
    let Ok(mut hub) = HUB.lock() else {
        return false;
    };
    if (!hub.enabled && !hub.collect) || hub.epoch != epoch || !hub.browsers.contains_key(&browser) {
        return false;
    }
    if hub.browsers[&browser].document != document {
        let started = |value: &str| {
            value
                .split_once('-')
                .and_then(|(stamp, _)| stamp.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0)
        };
        let Some(incoming) = started(document) else {
            return false;
        };
        if started(&hub.browsers[&browser].document).is_some_and(|previous| incoming < previous) {
            return false;
        }

        hub.pending.retain(|v| v.browser != browser);
        let entry = hub.browsers.get_mut(&browser).unwrap();
        entry.document = document.into();
        entry.replies.clear();
    }
    if nodes.is_empty() {
        let browser = hub.browsers.get_mut(&browser).unwrap();
        if browser.replies.len() < 256 {
            browser
                .replies
                .push_back(json!({"handshake":true,"document":document,"epoch":epoch}));
        }

        return true;
    }
    for node in nodes {
        let Some(id) = node["id"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
            continue;
        };
        let Some(revision) = node["revision"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
        else {
            continue;
        };
        let Some(text) = node["text"].as_str().filter(|v| v.len() <= 8192) else {
            continue;
        };
        crate::surfaces::observations::browser(epoch, text.as_bytes());
        if hub.collect {
            crate::dictionary::observe(32, text.as_bytes(), Some(Page::Utf8));
        }
        if !hub.enabled { continue; }
        if hub
            .pending
            .iter()
            .any(|v| v.browser == browser && v.id == id && v.revision == revision)
        {
            continue;
        }
        hub.pending.retain(|v| v.browser != browser || v.id != id);
        if hub.pending.len() >= 256 {
            continue;
        }

        hub.pending.push_back(Job {
            browser,
            document: document.into(),
            epoch,
            id,
            revision,
            text: text.into(),
            view: crate::surfaces::incoming_utf8(text).map(Arc::new),
        });
    }
    true
}
pub(crate) fn tick(service: Option<&mut Service>) {
    let Some(service) = service.filter(|value| value.ready) else {
        return;
    };
    // Each pending DOM node already carries a document and revision. Offer
    // every independent key before waiting for a slow sibling.
    let jobs = {
        let Ok(hub) = HUB.try_lock() else { return };
        if !hub.enabled { return; }
        hub.pending.clone()
    };
    for job in jobs {
        let parsed = job.view.is_none().then(|| Document::new(job.text.as_bytes(), Page::Utf8, &[]).ok()).flatten();
        let text = match job.view.as_deref().or(parsed.as_ref()) {
            Some(document) => match pipeline::render(document, service, 32, false) {
                pipeline::Output::Pending | pipeline::Output::Preview(_) => continue,
                pipeline::Output::Final(parts) => {
                    Some(parts.into_iter().map(|part| part.text).collect::<String>())
                }
                pipeline::Output::Failed => None,
            },
            None => None,
        };
        let Ok(mut hub) = HUB.lock() else { break };
        if !hub.enabled || hub.epoch != job.epoch {
            break;
        }
        let Some(index) = hub.pending.iter().position(|value| {
            value.browser == job.browser
                && value.document == job.document
                && value.id == job.id
                && value.revision == job.revision
        }) else { continue };
        hub.pending.remove(index);
        if let Some(text) = text {
            if let Some(browser) = hub
                .browsers
                .get_mut(&job.browser)
                .filter(|value| value.document == job.document)
            {
                if browser.replies.len() < 256 {
                    browser.replies.push_back(json!({"document":job.document,"epoch":job.epoch,"id":job.id,"revision":job.revision,"text":text}));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_cef_host_leaves_both_transports_inactive() {
        let host = unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null())
        };
        assert!(!host.is_null());
        let modules = [host as usize];
        unsafe {
            assert!(transport::install(&modules).is_err());
            assert!(in_process::install(&modules).is_err());
        }
    }

    #[test]
    fn bootstrap_commands_stay_small_after_configuration() {
        let config=json!({"enabled":true,"collectOnly":false,"epoch":u32::MAX,"external":false,"bridge":"samp-translator-4294967295"}).to_string();
        assert_eq!(DOM_STAGES.len(), 18);
        for stage in DOM_STAGES.iter() {
            assert!(stage.replace("__CEF_CONFIG__", &config).len() <= 1024);
        }
    }
    #[test]
    fn ready_replies_bypass_bootstrap_and_drain_in_batches() {
        let mut entry = Browser {
            stage: 0,
            document: String::new(),
            last: Instant::now() - Duration::from_secs(2),
            replies: (0..29)
                .map(|id| json!({"id":id,"text":"Label","epoch":7,"revision":1,"document":"test"}))
                .collect(),
        };
        let batch = next_command(&mut entry, true, false, 7, false, "test").unwrap();
        assert_eq!(batch.matches("?.apply(").count(), 29);
        assert!(entry.replies.is_empty());
        let bootstrap = next_command(&mut entry, true, false, 7, false, "test").unwrap();
        assert!(bootstrap.contains("s.ready=true"));
        assert!(!bootstrap.contains("__CEF_CONFIG__"));
        entry.stage = 2;
        entry.replies = (0..29).map(|id| json!({"id":id,"text":"Label"})).collect();
        while !entry.replies.is_empty() {
            let command = next_command(&mut entry, true, false, 7, true, "").unwrap();
            assert!(command.len() <= 1024);
            assert!(command.contains("?.apply("));
            assert_eq!(entry.stage, 2);
        }
    }

    #[test]
    fn rejects_old_documents_and_disabled_admission() {
        let browser = 77u32;
        {
            let mut hub = HUB.lock().unwrap();
            hub.enabled = true;
            hub.epoch = 7;
            hub.pending.clear();
            hub.browsers.clear();
            hub.browsers.insert(
                browser,
                Browser {
                    stage: 0,
                    document: String::new(),
                    last: Instant::now(),
                    replies: VecDeque::new(),
                },
            );
        }
        let owner = &browser as *const u32 as usize;
        let message = |document: &str, epoch: u32| {
            json!({"version":1,"document":document,"epoch":epoch,"nodes":[{"id":1,"revision":1,"text":"First"}]}).to_string()
        };
        assert!(receive(owner, &message("100-first", 7)));
        assert!(receive(owner, &message("100-first", 7)));
        assert_eq!(HUB.lock().unwrap().pending.len(), 1);
        assert!(!receive(owner, &message("100-first", 6)));
        assert!(receive(owner, &message("200-second", 7)));
        assert_eq!(
            HUB.lock().unwrap().pending.front().unwrap().document,
            "200-second"
        );
        assert!(!receive(owner, &message("100-first", 7)));
        let other_browser = 78u32;
        {
            let mut hub = HUB.lock().unwrap();
            hub.browsers.insert(
                other_browser,
                Browser {
                    stage: 0,
                    document: String::new(),
                    last: Instant::now(),
                    replies: VecDeque::new(),
                },
            );
        }
        let other_owner = &other_browser as *const u32 as usize;
        assert!(receive(other_owner, &message("150-other", 7)));
        {
            let hub = HUB.lock().unwrap();
            assert_eq!(hub.pending.len(), 2);
            assert!(
                hub.pending
                    .iter()
                    .any(|job| job.browser == browser && job.document == "200-second")
            );
            assert!(
                hub.pending
                    .iter()
                    .any(|job| job.browser == other_browser && job.document == "150-other")
            );
        }
        closed(browser);
        assert_eq!(HUB.lock().unwrap().pending.len(), 1);
        assert!(!receive(owner, &message("200-second", 7)));

        {
            let mut hub = HUB.lock().unwrap();
            hub.enabled = false;
            hub.pending.clear();
            hub.browsers.clear();
        }
        assert!(!receive(owner, &message("200-second", 7)));
    }
}
