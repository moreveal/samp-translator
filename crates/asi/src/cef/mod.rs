mod discovery;
mod in_process;
mod return_bridge;
mod transport;
use crate::{pipeline, service::Service};
use samp_text::{Document, Page};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
#[derive(Clone)]
struct Job {
    browser: u32,
    document: String,
    epoch: u32,
    id: u32,
    revision: u32,
    text: String,
}
struct Browser {
    stage: usize,
    document: String,
    last: Instant,
    replies: VecDeque<Value>,
}
struct Hub {
    enabled: bool,
    epoch: u32,
    browsers: HashMap<u32, Browser>,
    pending: VecDeque<Job>,
}
static DOM_STAGES: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| include_str!("dom.js").split("// @stage").collect());
static HUB: LazyLock<Mutex<Hub>> = LazyLock::new(|| {
    Mutex::new(Hub {
        enabled: false,
        epoch: 0,
        browsers: HashMap::new(),
        pending: VecDeque::new(),
    })
});
pub(crate) fn start() {
    unsafe {
        transport::start();
        in_process::start();
    }
}
pub(crate) fn configure(enabled: bool) {
    let epoch = crate::surfaces::translation_epoch();
    if let Ok(mut hub) = HUB.lock() {
        if hub.enabled != enabled || hub.epoch != epoch {
            hub.enabled = enabled;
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
    script_for(browser, true, "")
}
fn script_for(browser: u32, external: bool, bridge: &str) -> Option<String> {
    let mut hub = HUB.try_lock().ok()?;
    let enabled = hub.enabled;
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
    let stages = &*DOM_STAGES;
    if entry.stage > 0 || entry.last.elapsed() >= Duration::from_secs(1) {
        let command = stages.get(entry.stage)?;
        entry.stage += 1;
        if entry.stage == stages.len() {
            entry.stage = 0;
            entry.last = Instant::now();
        }
        return Some(
            command.replace(
                "__CEF_CONFIG__",
                &json!({"enabled":enabled,"epoch":epoch,"external":external,"bridge":bridge})
                    .to_string(),
            ),
        );
    }
    let reply = entry.replies.pop_front()?;
    Some(format!(
        "window[Symbol.for('samp.translator.dom.v1')]?.apply({reply});"
    ))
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
    let Some(nodes) = value["nodes"].as_array().filter(|v| v.len() <= 8) else {
        return false;
    };
    let Ok(mut hub) = HUB.lock() else {
        return false;
    };
    if !hub.enabled || hub.epoch != epoch || !hub.browsers.contains_key(&browser) {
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
        // TODO(SAMP-38): Remove temporary handshake diagnostics.
        transport::log("CEF local return handshake accepted.");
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
        // TODO(SAMP-38): Remove temporary admission counters after live validation.
        transport::log("CEF DOM source admitted.");
        hub.pending.push_back(Job {
            browser,
            document: document.into(),
            epoch,
            id,
            revision,
            text: text.into(),
        });
    }
    true
}
pub(crate) fn tick(service: Option<&mut Service>) {
    let Some(service) = service.filter(|v| v.ready && !v.busy()) else {
        return;
    };
    let job = HUB.try_lock().ok().and_then(|h| {
        if h.enabled {
            h.pending.front().cloned()
        } else {
            None
        }
    });
    let Some(job) = job else { return };
    let Ok(document) = Document::new(job.text.as_bytes(), Page::Utf8, &[]) else {
        return;
    };
    let result = pipeline::render(&document, service, 8, false);
    let text = match result {
        pipeline::Output::Pending | pipeline::Output::Preview(_) => return,
        pipeline::Output::Final(parts) => {
            Some(parts.into_iter().map(|p| p.text).collect::<String>())
        }
        pipeline::Output::Failed => None,
    };
    let Ok(mut hub) = HUB.lock() else { return };
    if !hub.enabled || hub.epoch != job.epoch {
        return;
    }
    if !hub.pending.front().is_some_and(|v| {
        v.browser == job.browser
            && v.document == job.document
            && v.id == job.id
            && v.revision == job.revision
    }) {
        return;
    }
    hub.pending.pop_front();
    // TODO(SAMP-38): Remove temporary completion counters after live validation.
    transport::log("CEF DOM model request completed.");
    if let Some(text) = text {
        if let Some(browser) = hub
            .browsers
            .get_mut(&job.browser)
            .filter(|v| v.document == job.document)
        {
            if browser.replies.len() < 256 {
                browser.replies.push_back(json!({"document":job.document,"epoch":job.epoch,"id":job.id,"revision":job.revision,"text":text}));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bootstrap_commands_stay_small_after_configuration() {
        let config=json!({"enabled":true,"epoch":u32::MAX,"external":false,"bridge":"samp-translator-4294967295"}).to_string();
        assert_eq!(DOM_STAGES.len(), 10);
        for stage in DOM_STAGES.iter() {
            assert!(stage.replace("__CEF_CONFIG__", &config).len() <= 1024);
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

// TODO(SAMP-38): Remove this diagnostic-only fixture export after live validation.
#[cfg(feature = "cef-fixture")]
#[unsafe(no_mangle)]
pub extern "system" fn TranslatorCefDiagnostic() -> u32 {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(start);
    configure(true);
    HUB.lock()
        .map(|hub| hub.pending.len() as u32)
        .unwrap_or_default()
}

// TODO(SAMP-38): Remove this diagnostic-only synthetic reply export.
#[cfg(feature = "cef-fixture")]
#[unsafe(no_mangle)]
pub extern "system" fn TranslatorCefDiagnosticAnswer() -> u32 {
    let mut hub = HUB.lock().unwrap();
    let mut count = 0;
    while let Some(job) = hub.pending.pop_front() {
        if let Some(browser) = hub.browsers.get_mut(&job.browser) {
            browser.replies.push_back(json!({"document":job.document,"epoch":job.epoch,"id":job.id,"revision":job.revision,"text":"TranslatedFixture"}));
            count += 1;
        }
    }
    count
}
