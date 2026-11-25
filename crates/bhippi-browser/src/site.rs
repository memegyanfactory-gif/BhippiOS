//! Which "site" a URL belongs to, for the per-site allow prompts agents get,
//! and the rules that decide whether an agent may use one. Pure logic.
//!
//! A site is the registrable domain ("example.com" for "docs.example.com",
//! "example.co.uk" for "www.example.co.uk"). Without a full public suffix
//! list, a short built-in list covers the common multi-part suffixes and
//! hosting domains where every subdomain belongs to someone else
//! (`github.io`, `vercel.app`, …). Local addresses (`localhost`, IPs) are
//! their own site, without the port.

use std::collections::HashSet;

use url::Url;

/// Second-level suffixes under which names are registered ("co.uk"), and
/// shared hosting domains whose subdomains belong to different owners.
const MULTI_PART_SUFFIXES: &[&str] = &[
    // Country codes with second-level registrations.
    "co.uk",
    "org.uk",
    "ac.uk",
    "gov.uk",
    "me.uk",
    "ltd.uk",
    "plc.uk",
    "net.uk",
    "co.in",
    "net.in",
    "org.in",
    "gov.in",
    "ac.in",
    "edu.in",
    "firm.in",
    "gen.in",
    "ind.in",
    "com.au",
    "net.au",
    "org.au",
    "edu.au",
    "gov.au",
    "co.nz",
    "org.nz",
    "net.nz",
    "govt.nz",
    "co.jp",
    "ne.jp",
    "or.jp",
    "ac.jp",
    "go.jp",
    "co.kr",
    "or.kr",
    "com.br",
    "net.br",
    "org.br",
    "gov.br",
    "com.cn",
    "net.cn",
    "org.cn",
    "gov.cn",
    "com.hk",
    "com.sg",
    "com.tw",
    "com.mx",
    "com.ar",
    "com.tr",
    "co.za",
    "org.za",
    "co.il",
    "com.my",
    "com.ph",
    "com.pk",
    "com.ng",
    "com.eg",
    "com.sa",
    "com.ua",
    "co.id",
    "or.id",
    "ac.id",
    "co.th",
    "in.th",
    "com.vn",
    "com.co",
    "com.pe",
    "com.es",
    "com.pl",
    "com.ru",
    // Hosting where each subdomain is a different site.
    "github.io",
    "gitlab.io",
    "vercel.app",
    "netlify.app",
    "pages.dev",
    "workers.dev",
    "herokuapp.com",
    "web.app",
    "firebaseapp.com",
    "azurewebsites.net",
    "cloudfront.net",
    "blogspot.com",
    "appspot.com",
    "onrender.com",
    "fly.dev",
    "glitch.me",
    "repl.co",
    "ngrok.io",
    "ngrok-free.app",
    "trycloudflare.com",
    "s3.amazonaws.com",
    "codeberg.page",
];

/// The site a URL belongs to, lower case. `None` for pages that are not on
/// any site (`about:blank`, `data:` pages) or for text that is not a URL.
pub fn site_of(url: &str) -> Option<String> {
    let parsed = Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    site_of_host(&host)
}

/// The site of a bare host name ("docs.example.com" → "example.com").
pub fn site_of_host(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    // IP addresses and single-label hosts (localhost, intranet names) are their own site.
    let bare = host.trim_matches(['[', ']']);
    if bare.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return Some(match bare {
            "127.0.0.1" | "::1" | "0.0.0.0" => "localhost".to_string(),
            _ => host,
        });
    }
    let labels: Vec<&str> = host.split('.').collect();
    // The longest known suffix the host ends with decides how many labels the site keeps.
    let suffix_labels = MULTI_PART_SUFFIXES
        .iter()
        .filter(|s| host.ends_with(&format!(".{s}")) || host == **s)
        .map(|s| s.split('.').count())
        .max()
        .unwrap_or(1);
    let keep = (suffix_labels + 1).min(labels.len());
    Some(labels[labels.len() - keep..].join("."))
}

/// What the user answered to "Mercury wants to use example.com".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteDecision {
    /// This chat may use the site until the app quits.
    AllowOnce,
    /// Every agent may use the site from now on (saved in settings).
    AlwaysAllow,
    Deny,
}

/// The sites agents may use: the saved always-allowed list, plus sites one
/// chat was allowed for this run of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteRules {
    always: Vec<String>,
    granted: HashSet<(String, String)>,
}

impl SiteRules {
    pub fn new(always: Vec<String>) -> Self {
        let mut rules = Self::default();
        rules.set_always(always);
        rules
    }

    /// Replaces the saved list (cleaned, de-duplicated, sorted).
    pub fn set_always(&mut self, always: Vec<String>) {
        let mut list: Vec<String> = always
            .iter()
            .filter_map(|s| {
                let s = s.trim();
                // Entries may be typed as URLs or hosts; keep the site.
                site_of(s).or_else(|| site_of_host(s))
            })
            .collect();
        list.sort();
        list.dedup();
        self.always = list;
    }

    pub fn always(&self) -> &[String] {
        &self.always
    }

    /// Whether `chat` may use `site` without asking.
    pub fn allows(&self, chat: &str, site: &str) -> bool {
        self.always.iter().any(|s| s == site)
            || self.granted.contains(&(chat.to_string(), site.to_string()))
    }

    /// Records an answer. True when the saved list changed.
    pub fn decide(&mut self, chat: &str, site: &str, decision: SiteDecision) -> bool {
        match decision {
            SiteDecision::AllowOnce => {
                self.granted.insert((chat.to_string(), site.to_string()));
                false
            }
            SiteDecision::AlwaysAllow => {
                if self.always.iter().any(|s| s == site) {
                    return false;
                }
                self.always.push(site.to_string());
                self.always.sort();
                true
            }
            SiteDecision::Deny => false,
        }
    }

    /// Takes a site off the saved list (and every chat's grant for it).
    pub fn remove(&mut self, site: &str) -> bool {
        let before = self.always.len();
        self.always.retain(|s| s != site);
        self.granted.retain(|(_, s)| s != site);
        before != self.always.len()
    }
}

/// One open question: an agent's tool call waits on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitePrompt {
    pub id: u64,
    pub chat_id: String,
    /// The chat's planet name ("Mercury").
    pub agent: String,
    pub site: String,
}

/// Why an agent may not use a site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SiteRefused {
    Denied(String),
    /// Nobody answered in time.
    TimedOut(String),
}

impl std::fmt::Display for SiteRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied(site) => write!(
                f,
                "The user denied access to {site}. Do not try this site again unless the user asks."
            ),
            Self::TimedOut(site) => write!(
                f,
                "The user did not answer the request to use {site} in time, so it was not opened. \
                 Ask the user to allow it in the browser pane, then try again."
            ),
        }
    }
}

type Persist = Box<dyn Fn(Vec<String>) + Send + Sync>;
type Changed = Box<dyn Fn() + Send + Sync>;

struct Waiting {
    prompt: SitePrompt,
    waiters: Vec<std::sync::mpsc::Sender<SiteDecision>>,
}

/// The allow rules plus the open prompts, shared by the agents' tool calls
/// (which block on a prompt) and the UI (which shows and answers them).
pub struct SiteGate {
    rules: std::sync::Mutex<SiteRules>,
    waiting: std::sync::Mutex<Vec<Waiting>>,
    next_id: std::sync::atomic::AtomicU64,
    changed: Changed,
    persist: std::sync::Mutex<Option<Persist>>,
}

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl SiteGate {
    /// `changed` runs whenever a prompt opens or closes (to redraw the UI).
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            rules: std::sync::Mutex::new(SiteRules::default()),
            waiting: std::sync::Mutex::new(Vec::new()),
            next_id: std::sync::atomic::AtomicU64::new(1),
            changed: Box::new(changed),
            persist: std::sync::Mutex::new(None),
        }
    }

    /// Called with the whole list whenever "Always allow" adds a site.
    pub fn set_persist(&self, persist: impl Fn(Vec<String>) + Send + Sync + 'static) {
        *lock(&self.persist) = Some(Box::new(persist));
    }

    pub fn set_always(&self, always: Vec<String>) {
        lock(&self.rules).set_always(always);
    }

    pub fn always(&self) -> Vec<String> {
        lock(&self.rules).always().to_vec()
    }

    /// Takes a site off the saved list; the caller saves the new list.
    pub fn remove(&self, site: &str) -> Vec<String> {
        let mut rules = lock(&self.rules);
        rules.remove(site);
        rules.always().to_vec()
    }

    pub fn allows(&self, chat: &str, site: &str) -> bool {
        lock(&self.rules).allows(chat, site)
    }

    /// The questions waiting for the user, oldest first.
    pub fn prompts(&self) -> Vec<SitePrompt> {
        lock(&self.waiting).iter().map(|w| w.prompt.clone()).collect()
    }

    /// Blocks until `chat` may use `site`: at once when allowed, else after
    /// the user answers the prompt (one prompt per chat and site, shared by
    /// calls that arrive meanwhile). Never call it on the UI thread.
    pub fn request(
        &self,
        chat: &str,
        agent: &str,
        site: &str,
        timeout: std::time::Duration,
    ) -> Result<(), SiteRefused> {
        if self.allows(chat, site) {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let id = {
            let mut waiting = lock(&self.waiting);
            match waiting.iter_mut().find(|w| w.prompt.chat_id == chat && w.prompt.site == site) {
                Some(open) => {
                    open.waiters.push(tx);
                    open.prompt.id
                }
                None => {
                    let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    waiting.push(Waiting {
                        prompt: SitePrompt {
                            id,
                            chat_id: chat.to_string(),
                            agent: agent.to_string(),
                            site: site.to_string(),
                        },
                        waiters: vec![tx],
                    });
                    id
                }
            }
        };
        (self.changed)();
        match rx.recv_timeout(timeout) {
            Ok(SiteDecision::Deny) => Err(SiteRefused::Denied(site.to_string())),
            Ok(_) => Ok(()),
            Err(_) => {
                // Close the question so the pane does not keep asking.
                lock(&self.waiting).retain(|w| w.prompt.id != id);
                (self.changed)();
                Err(SiteRefused::TimedOut(site.to_string()))
            }
        }
    }

    /// Answers prompt `id`, wakes every call waiting on it, and saves the
    /// list when "Always allow" changed it. False when the prompt is gone.
    pub fn answer(&self, id: u64, decision: SiteDecision) -> bool {
        let Some(open) = ({
            let mut waiting = lock(&self.waiting);
            waiting.iter().position(|w| w.prompt.id == id).map(|ix| waiting.remove(ix))
        }) else {
            return false;
        };
        let saved = {
            let mut rules = lock(&self.rules);
            rules
                .decide(&open.prompt.chat_id, &open.prompt.site, decision)
                .then(|| rules.always().to_vec())
        };
        if let Some(list) = saved
            && let Some(persist) = lock(&self.persist).as_ref()
        {
            persist(list);
        }
        for waiter in open.waiters {
            let _ = waiter.send(decision);
        }
        (self.changed)();
        true
    }

    /// Shows a prompt nobody waits on (the smoke run's screenshot).
    pub fn demo_prompt(&self, chat: &str, agent: &str, site: &str) {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        lock(&self.waiting).push(Waiting {
            prompt: SitePrompt { id, chat_id: chat.into(), agent: agent.into(), site: site.into() },
            waiters: Vec::new(),
        });
        (self.changed)();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn calls_wait_for_the_answer() {
        let redraws = Arc::new(AtomicUsize::new(0));
        let counter = redraws.clone();
        let gate = Arc::new(SiteGate::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        let saved = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = saved.clone();
        gate.set_persist(move |list| *sink.lock().unwrap() = list);
        gate.set_always(vec!["docs.rs".into()]);
        assert_eq!(gate.request("c1", "Mercury", "docs.rs", Duration::ZERO), Ok(()));

        // Two calls for the same chat and site share one prompt.
        let spawn = |gate: Arc<SiteGate>| {
            std::thread::spawn(move || {
                gate.request("c1", "Mercury", "example.com", Duration::from_secs(10))
            })
        };
        let (a, b) = (spawn(gate.clone()), spawn(gate.clone()));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while gate.prompts().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        let prompts = gate.prompts();
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert_eq!(
            (prompts[0].agent.as_str(), prompts[0].site.as_str()),
            ("Mercury", "example.com")
        );
        assert!(gate.answer(prompts[0].id, SiteDecision::AlwaysAllow));
        assert_eq!(a.join().unwrap(), Ok(()));
        assert_eq!(b.join().unwrap(), Ok(()));
        assert!(gate.prompts().is_empty());
        assert_eq!(*saved.lock().unwrap(), ["docs.rs", "example.com"]);
        assert!(!gate.answer(prompts[0].id, SiteDecision::Deny), "already answered");
        assert!(redraws.load(Ordering::SeqCst) >= 2);

        // Deny and timeout come back as errors and leave nothing open.
        let denied = spawn_request(&gate, "c2", "evil.test");
        wait_for_prompt(&gate);
        gate.answer(gate.prompts()[0].id, SiteDecision::Deny);
        assert_eq!(denied.join().unwrap(), Err(SiteRefused::Denied("evil.test".into())));
        assert_eq!(
            gate.request("c2", "Venus", "slow.test", Duration::from_millis(30)),
            Err(SiteRefused::TimedOut("slow.test".into()))
        );
        assert!(gate.prompts().is_empty());
        assert!(SiteRefused::Denied("x.test".into()).to_string().contains("denied"));

        // Allow once lets that chat in for the rest of the run only.
        let once = spawn_request(&gate, "c3", "news.test");
        wait_for_prompt(&gate);
        gate.answer(gate.prompts()[0].id, SiteDecision::AllowOnce);
        assert_eq!(once.join().unwrap(), Ok(()));
        assert!(gate.allows("c3", "news.test") && !gate.allows("c4", "news.test"));
        assert_eq!(gate.remove("example.com"), ["docs.rs"]);
    }

    fn spawn_request(
        gate: &Arc<SiteGate>,
        chat: &'static str,
        site: &'static str,
    ) -> std::thread::JoinHandle<Result<(), SiteRefused>> {
        let gate = gate.clone();
        std::thread::spawn(move || gate.request(chat, "Venus", site, Duration::from_secs(10)))
    }

    fn wait_for_prompt(gate: &SiteGate) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while gate.prompts().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn sites_are_registrable_domains() {
        assert_eq!(site_of("https://docs.example.com/a?b").as_deref(), Some("example.com"));
        assert_eq!(site_of("https://example.com").as_deref(), Some("example.com"));
        assert_eq!(site_of("http://WWW.Example.COM./x").as_deref(), Some("example.com"));
        assert_eq!(site_of("https://www.bbc.co.uk/news").as_deref(), Some("bbc.co.uk"));
        assert_eq!(site_of("https://a.b.example.com.au").as_deref(), Some("example.com.au"));
        assert_eq!(site_of("https://me.github.io/blog").as_deref(), Some("me.github.io"));
        assert_eq!(site_of("https://x.y.me.github.io").as_deref(), Some("me.github.io"));
        assert_eq!(site_of("https://app-1.vercel.app").as_deref(), Some("app-1.vercel.app"));
        assert_eq!(site_of("http://localhost:5173/").as_deref(), Some("localhost"));
        assert_eq!(site_of("http://127.0.0.1:8080").as_deref(), Some("localhost"));
        assert_eq!(site_of("http://[::1]:3000").as_deref(), Some("localhost"));
        assert_eq!(site_of("http://192.168.1.4/").as_deref(), Some("192.168.1.4"));
        assert_eq!(site_of("http://intranet/x").as_deref(), Some("intranet"));
        assert_eq!(site_of("about:blank"), None);
        assert_eq!(site_of("data:text/html,hi"), None);
        assert_eq!(site_of("not a url"), None);
        assert_eq!(site_of_host("Mail.Google.com").as_deref(), Some("google.com"));
    }

    #[test]
    fn allow_rules() {
        let mut rules = SiteRules::new(vec![
            "https://www.rust-lang.org/learn".into(),
            "docs.rs".into(),
            "docs.rs".into(),
            "  ".into(),
        ]);
        assert_eq!(rules.always(), ["docs.rs", "rust-lang.org"]);
        assert!(rules.allows("chat-a", "docs.rs"));
        assert!(!rules.allows("chat-a", "example.com"));

        // Allow once: only that chat, not saved.
        assert!(!rules.decide("chat-a", "example.com", SiteDecision::AllowOnce));
        assert!(rules.allows("chat-a", "example.com"));
        assert!(!rules.allows("chat-b", "example.com"));

        // Deny changes nothing.
        assert!(!rules.decide("chat-b", "evil.test", SiteDecision::Deny));
        assert!(!rules.allows("chat-b", "evil.test"));

        // Always: every chat, saved; a second time is not a change.
        assert!(rules.decide("chat-b", "github.com", SiteDecision::AlwaysAllow));
        assert!(!rules.decide("chat-c", "github.com", SiteDecision::AlwaysAllow));
        assert!(rules.allows("chat-z", "github.com"));
        assert_eq!(rules.always(), ["docs.rs", "github.com", "rust-lang.org"]);

        // Removing takes back the saved entry and grants for it.
        assert!(rules.remove("github.com"));
        assert!(!rules.remove("github.com"));
        assert!(!rules.allows("chat-z", "github.com"));
        rules.remove("example.com");
        assert!(!rules.allows("chat-a", "example.com"));
    }
}
