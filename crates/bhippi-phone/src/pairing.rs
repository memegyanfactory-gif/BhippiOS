//! Pairing a phone: one-time pairing codes, the PC's Allow / Deny, and the
//! long-lived device tokens a paired phone presents. Only SHA-256 hashes of
//! tokens are stored (setting [`DEVICES_KEY`]); checks compare in constant
//! time. Codes and tokens are never logged.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use bhippi_core::SharedStore;
use ring::rand::SecureRandom as _;
use serde::{Deserialize, Serialize};

/// Setting: the paired phones (JSON array of [`Device`]).
pub const DEVICES_KEY: &str = "phone.devices";
/// Pairing codes use letters and digits that are hard to confuse.
pub const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 10;
/// How long a code works.
pub const CODE_TTL: Duration = Duration::from_secs(10 * 60);
/// Wrong codes before the current one is burned.
pub const MAX_WRONG: u32 = 5;
/// How long the PC waits for Allow / Deny.
pub const REQUEST_TTL: Duration = Duration::from_secs(120);

/// Fills `bytes` from the system's secure random source.
pub fn fill_random(bytes: &mut [u8]) {
    ring::rand::SystemRandom::new().fill(bytes).expect("the system random source works");
}

/// A random id or token: `n` random bytes, base64url without padding.
pub fn random_token(n: usize) -> String {
    let mut bytes = vec![0u8; n];
    fill_random(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A pairing code: [`CODE_LEN`] characters from [`CODE_ALPHABET`].
pub fn new_code() -> String {
    let mut out = String::with_capacity(CODE_LEN);
    let n = CODE_ALPHABET.len() as u32;
    // Rejection sampling keeps every character equally likely.
    let limit = 256 - (256 % n);
    while out.len() < CODE_LEN {
        let mut b = [0u8; 16];
        fill_random(&mut b);
        for v in b {
            if u32::from(v) < limit && out.len() < CODE_LEN {
                out.push(CODE_ALPHABET[(u32::from(v) % n) as usize] as char);
            }
        }
    }
    out
}

/// A code as typed: upper case, spaces and dashes removed.
pub fn normalize_code(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

pub fn hash_token(token: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, token.as_bytes());
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Equal without leaking where they differ.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// A paired phone as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// SHA-256 of its token, lower-case hex.
    pub token_hash: String,
    /// Unix milliseconds.
    pub paired_at: i64,
    #[serde(default)]
    pub last_seen: i64,
    #[serde(default)]
    pub last_address: String,
}

/// The paired phones, kept in the store's settings table.
#[derive(Clone)]
pub struct Devices {
    store: SharedStore,
}

impl Devices {
    pub fn new(store: SharedStore) -> Self {
        Self { store }
    }

    pub fn list(&self) -> Vec<Device> {
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        store
            .get_setting(DEVICES_KEY)
            .ok()
            .flatten()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self, devices: &[Device]) {
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let text = serde_json::to_string(devices).unwrap_or_else(|_| "[]".into());
        let _ = store.set_setting(DEVICES_KEY, &text);
    }

    /// Pairs a phone: returns the stored device and its token (shown once).
    pub fn add(&self, name: &str, address: &str) -> (Device, String) {
        let token = random_token(32);
        let device = Device {
            id: random_token(9),
            name: clean_name(name),
            token_hash: hash_token(&token),
            paired_at: now_ms(),
            last_seen: now_ms(),
            last_address: address.to_string(),
        };
        let mut all = self.list();
        all.push(device.clone());
        self.save(&all);
        (device, token)
    }

    /// The device a token belongs to, if any.
    pub fn check(&self, token: &str) -> Option<Device> {
        if token.is_empty() || token.len() > 200 {
            return None;
        }
        let hash = hash_token(token);
        // Every stored hash is compared, so timing says nothing about which matched.
        let mut found = None;
        for device in self.list() {
            if constant_time_eq(device.token_hash.as_bytes(), hash.as_bytes()) {
                found = Some(device);
            }
        }
        found
    }

    /// Notes when and from where a device was last seen.
    pub fn touch(&self, id: &str, address: &str) {
        let mut all = self.list();
        if let Some(device) = all.iter_mut().find(|d| d.id == id) {
            device.last_seen = now_ms();
            device.last_address = address.to_string();
            self.save(&all);
        }
    }

    pub fn remove(&self, id: &str) -> bool {
        let mut all = self.list();
        let before = all.len();
        all.retain(|d| d.id != id);
        self.save(&all);
        all.len() != before
    }
}

/// A device name as the phone sent it: one line, at most 48 characters.
pub fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect::<String>();
    let name = name.trim();
    let name: String = name.chars().take(48).collect();
    if name.is_empty() { "Phone".into() } else { name }
}

/// Where a pairing request stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestState {
    Pending,
    /// Allowed: the token, handed to the phone once.
    Approved {
        device: Device,
        token: Option<String>,
    },
    Denied,
    Expired,
}

/// A phone asking to pair, waiting for the PC.
#[derive(Debug, Clone)]
pub struct PairRequest {
    pub id: String,
    pub name: String,
    pub address: IpAddr,
    pub at: Instant,
    pub state: RequestState,
}

/// Why a pairing attempt was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairError {
    WrongCode,
    TooManyTries,
    Busy,
}

impl PairError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::WrongCode => "That code is not right, or it has expired. Scan the QR code again.",
            Self::TooManyTries => "Too many tries. Wait a minute, then scan the new QR code.",
            Self::Busy => "Another phone is waiting for the PC. Try again in a moment.",
        }
    }
}

/// The current code, the pending requests and the per-address limits.
pub struct Pairing {
    code: String,
    code_made: Instant,
    wrong: u32,
    requests: HashMap<String, PairRequest>,
    /// Attempts per address in the last minute.
    attempts: HashMap<IpAddr, Vec<Instant>>,
}

impl Default for Pairing {
    fn default() -> Self {
        Self::new()
    }
}

impl Pairing {
    pub fn new() -> Self {
        Self {
            code: new_code(),
            code_made: Instant::now(),
            wrong: 0,
            requests: HashMap::new(),
            attempts: HashMap::new(),
        }
    }

    /// The code to show, made again when it expired or was burned.
    pub fn code(&mut self, now: Instant) -> String {
        if now.duration_since(self.code_made) >= CODE_TTL || self.wrong >= MAX_WRONG {
            self.renew(now);
        }
        self.code.clone()
    }

    pub fn renew(&mut self, now: Instant) {
        self.code = new_code();
        self.code_made = now;
        self.wrong = 0;
    }

    /// A phone sent `code`: on a match, a request for the PC to allow.
    pub fn request(
        &mut self,
        code: &str,
        name: &str,
        address: IpAddr,
        now: Instant,
    ) -> Result<PairRequest, PairError> {
        let tries = self.attempts.entry(address).or_default();
        tries.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        if tries.len() >= 5 {
            return Err(PairError::TooManyTries);
        }
        tries.push(now);
        let current = self.code(now);
        if !constant_time_eq(normalize_code(code).as_bytes(), current.as_bytes()) {
            self.wrong += 1;
            return Err(PairError::WrongCode);
        }
        self.expire(now);
        if self.requests.values().filter(|r| r.state == RequestState::Pending).count() >= 3 {
            return Err(PairError::Busy);
        }
        // One use: the next phone needs the next code.
        self.renew(now);
        let request = PairRequest {
            id: random_token(12),
            name: clean_name(name),
            address,
            at: now,
            state: RequestState::Pending,
        };
        self.requests.insert(request.id.clone(), request.clone());
        Ok(request)
    }

    fn expire(&mut self, now: Instant) {
        for request in self.requests.values_mut() {
            if request.state == RequestState::Pending
                && now.duration_since(request.at) >= REQUEST_TTL
            {
                request.state = RequestState::Expired;
            }
        }
        // Answered requests are kept a while for the phone to collect.
        self.requests.retain(|_, r| now.duration_since(r.at) < REQUEST_TTL * 2);
    }

    /// Requests waiting for the PC.
    pub fn pending(&mut self, now: Instant) -> Vec<PairRequest> {
        self.expire(now);
        let mut out: Vec<PairRequest> =
            self.requests.values().filter(|r| r.state == RequestState::Pending).cloned().collect();
        out.sort_by_key(|r| r.at);
        out
    }

    /// The PC answered. Allowing pairs the device in `devices`.
    pub fn answer(&mut self, id: &str, allow: bool, devices: &Devices, now: Instant) -> bool {
        self.expire(now);
        let Some(request) = self.requests.get_mut(id) else { return false };
        if request.state != RequestState::Pending {
            return false;
        }
        request.state = if allow {
            let (device, token) = devices.add(&request.name, &request.address.to_string());
            RequestState::Approved { device, token: Some(token) }
        } else {
            RequestState::Denied
        };
        true
    }

    /// What the phone sees when it asks about its request. The token is
    /// handed out once; asking again after that says approved without it.
    pub fn poll(&mut self, id: &str, address: IpAddr, now: Instant) -> Option<RequestState> {
        self.expire(now);
        let request = self.requests.get_mut(id)?;
        // Only the phone that asked may collect.
        if request.address != address {
            return None;
        }
        let state = request.state.clone();
        if let RequestState::Approved { token, .. } = &mut request.state {
            token.take();
        }
        Some(state)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use bhippi_store::Store;

    use super::*;

    fn devices() -> Devices {
        Devices::new(Arc::new(Mutex::new(Store::open_in_memory().unwrap())))
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn codes_use_the_alphabet_and_are_random() {
        let a = new_code();
        assert_eq!(a.len(), CODE_LEN);
        assert!(a.bytes().all(|b| CODE_ALPHABET.contains(&b)));
        assert_ne!(a, new_code());
        assert_eq!(normalize_code(" abcd-efgh 23 "), "ABCDEFGH23");
    }

    #[test]
    fn tokens_are_stored_hashed_and_checked() {
        let devices = devices();
        let (device, token) = devices.add("Pixel 8 · Chrome\n", "192.168.1.5");
        assert_eq!(device.name, "Pixel 8 · Chrome");
        assert_ne!(device.token_hash, token);
        assert_eq!(device.token_hash, hash_token(&token));
        let stored = devices.store.lock().unwrap().get_setting(DEVICES_KEY).unwrap().unwrap();
        assert!(!stored.contains(&token), "the token itself is never stored");
        assert_eq!(devices.check(&token).map(|d| d.id), Some(device.id.clone()));
        assert!(devices.check("nope").is_none());
        assert!(devices.check("").is_none());
        assert!(devices.remove(&device.id));
        assert!(devices.check(&token).is_none(), "removed phones are refused at once");
        assert!(!devices.remove(&device.id));
    }

    #[test]
    fn a_code_pairs_once_after_the_pc_allows() {
        let devices = devices();
        let mut pairing = Pairing::new();
        let now = Instant::now();
        let code = pairing.code(now);
        let phone = ip("192.168.1.5");
        let request = pairing.request(&code.to_lowercase(), "Pixel", phone, now).unwrap();
        assert_eq!(pairing.poll(&request.id, phone, now), Some(RequestState::Pending));
        // The code was used up.
        assert_eq!(
            pairing.request(&code, "Other", ip("192.168.1.6"), now).unwrap_err(),
            PairError::WrongCode
        );
        assert_ne!(pairing.code(now), code);
        // Another address cannot collect the answer.
        assert!(pairing.answer(&request.id, true, &devices, now));
        assert_eq!(pairing.poll(&request.id, ip("192.168.1.9"), now), None);
        let Some(RequestState::Approved { device, token: Some(token) }) =
            pairing.poll(&request.id, phone, now)
        else {
            panic!("approved with a token");
        };
        assert_eq!(devices.check(&token).map(|d| d.id), Some(device.id));
        // Handed out once.
        assert!(matches!(
            pairing.poll(&request.id, phone, now),
            Some(RequestState::Approved { token: None, .. })
        ));
        assert!(!pairing.answer(&request.id, false, &devices, now), "already answered");
    }

    #[test]
    fn denied_and_expired_requests_pair_nothing() {
        let devices = devices();
        let mut pairing = Pairing::new();
        let now = Instant::now();
        let phone = ip("10.0.0.4");
        let code = pairing.code(now);
        let denied = pairing.request(&code, "A", phone, now).unwrap();
        assert!(pairing.answer(&denied.id, false, &devices, now));
        assert_eq!(pairing.poll(&denied.id, phone, now), Some(RequestState::Denied));
        let code = pairing.code(now);
        let late = pairing.request(&code, "B", phone, now).unwrap();
        let later = now + REQUEST_TTL + Duration::from_secs(1);
        assert_eq!(pairing.poll(&late.id, phone, later), Some(RequestState::Expired));
        assert!(!pairing.answer(&late.id, true, &devices, later));
        assert!(devices.list().is_empty());
    }

    #[test]
    fn wrong_codes_burn_the_code_and_addresses_are_rate_limited() {
        let mut pairing = Pairing::new();
        let now = Instant::now();
        let code = pairing.code(now);
        for n in 0..MAX_WRONG {
            let from = ip(&format!("192.168.0.{}", n + 10));
            assert_eq!(
                pairing.request("WRONGCODE1", "x", from, now).unwrap_err(),
                PairError::WrongCode
            );
        }
        assert_ne!(pairing.code(now), code, "burned after too many wrong tries");
        let phone = ip("192.168.0.50");
        for _ in 0..5 {
            let _ = pairing.request("WRONGCODE1", "x", phone, now);
        }
        let code = pairing.code(now);
        assert_eq!(pairing.request(&code, "x", phone, now).unwrap_err(), PairError::TooManyTries);
        // A minute later it may try again.
        let later = now + Duration::from_secs(61);
        let code = pairing.code(later);
        assert!(pairing.request(&code, "x", phone, later).is_ok());
    }

    #[test]
    fn codes_expire() {
        let mut pairing = Pairing::new();
        let now = Instant::now();
        let code = pairing.code(now);
        assert_ne!(pairing.code(now + CODE_TTL), code);
    }

    #[test]
    fn constant_time_eq_is_plain_equality() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
