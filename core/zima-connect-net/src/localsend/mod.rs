//! LocalSend compatibility (protocol v2, <https://github.com/localsend/protocol>).
//!
//! Makes this device show up in the LocalSend app and lets it send files to LocalSend devices
//! (phones, computers) on the same network. Discovery is UDP multicast on 224.0.0.167:53317,
//! transfers are HTTPS with self-signed certificates on both sides (the SHA-256 of a certificate
//! is the device's fingerprint). Receiving always asks first: nothing is written until the user
//! accepts.
//!
//! Nothing listens while the device is hidden. The ports are open while it is visible
//! ([`LocalSend::show_for`]), for a moment while the user looks for devices
//! ([`LocalSend::look_around`], the others answer by calling back) and until an accepted
//! transfer ends.

mod client;
mod discovery;
mod server;

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use rustls::crypto::{ring as ring_provider, CryptoProvider};
use rustls::pki_types::CertificateDer;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{broadcast, oneshot, Notify};

use crate::visibility::Visibility;

/// The port LocalSend uses for discovery and (by default) transfers.
pub const PORT: u16 = 53317;
const API: &str = "/api/localsend/v2";
/// How long a question waits for the person.
const ASK_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a device found earlier stays on the list while this one is hidden.
const PEER_TTL: Duration = Duration::from_secs(10 * 60);
/// While visible the others are asked every 30 s, so a silent one is gone sooner.
const PEER_TTL_VISIBLE: Duration = Duration::from_secs(95);
/// How long the ports stay open to hear who is around.
const LOOK: Duration = Duration::from_secs(30);
const MAX_PEERS: usize = 50;

pub struct Config {
    /// Where the certificate is kept (so the fingerprint stays the same).
    pub data_dir: PathBuf,
    /// Where accepted files are saved.
    pub receive_dir: PathBuf,
    pub alias: String,
    pub model: String,
    /// "mobile" | "desktop" | "headless" | …
    pub device_type: String,
    /// TCP port to listen on; 0 picks a free one (the default LocalSend port is [`PORT`]).
    /// When it is taken, another free one is used.
    pub port: u16,
    /// Announce on the network and listen for others. Off in tests.
    pub discovery: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    alias: String,
    #[serde(default = "version")]
    version: String,
    #[serde(default)]
    device_model: Option<String>,
    #[serde(default)]
    device_type: Option<String>,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    protocol: Option<String>,
    #[serde(default)]
    download: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    announce: Option<bool>,
}

fn version() -> String {
    "2.1".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Peer {
    pub fingerprint: String,
    pub alias: String,
    pub model: Option<String>,
    pub device_type: String,
    pub ip: String,
    pub port: u16,
    pub https: bool,
    pub last_seen: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LsFile {
    pub id: String,
    pub name: String,
    pub size: u64,
}

/// The question waiting for [`LocalSend::decide`].
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Pending {
    pub session: String,
    pub from: String,
    pub files: Vec<LsFile>,
    /// A message rather than files; its text arrives only after it is accepted.
    pub message: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LsEvent {
    /// Somebody wants to send files here. Answer with [`LocalSend::decide`].
    Incoming {
        session: String,
        from: String,
        files: Vec<LsFile>,
    },
    /// Nobody answered in time, or the sender gave up before the answer.
    Missed { session: String, from: String },
    /// One file arrived and is saved.
    Received {
        from: String,
        name: String,
        path: String,
        size: u64,
    },
    /// An accepted message, only after [`LocalSend::set_messages`].
    Message { from: String, text: String },
    /// Files were refused because they would not fit on the disk.
    NoSpace { from: String },
    /// The sender stopped, or everything arrived.
    Done { session: String },
    /// The list of devices nearby changed.
    Peers,
}

/// Why sending failed; get it with `error.downcast_ref::<SendError>()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendFailure {
    Declined,
    Busy,
    NeedsPin,
    Unreachable,
    FileGone,
    FileUnreadable,
    Stopped,
}

#[derive(Debug)]
pub struct SendError {
    pub reason: SendFailure,
    message: String,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SendError {}

struct Inner {
    alias: Mutex<String>,
    model: String,
    device_type: String,
    receive_dir: PathBuf,
    certificate: CertificateDer<'static>,
    key: Vec<u8>,
    fingerprint: String,
    port: AtomicU16,
    peers: Mutex<HashMap<String, Peer>>,
    events: broadcast::Sender<LsEvent>,
    session: Mutex<Option<server::Session>>,
    /// Accept transfers. Sending to others always works.
    visible: Visibility,
    looking: Visibility,
    messages: AtomicBool,
    door: server::Door,
    /// Counts how often everything was closed on purpose.
    closed: AtomicU64,
    /// Announce now: the user made the device visible or looks for others.
    announce: Notify,
}

#[derive(Clone)]
pub struct LocalSend {
    inner: Arc<Inner>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn rand_hex(n: usize) -> String {
    use rand::RngCore;
    let mut b = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A name that can only create a file in the target folder and that reads as it is.
fn safe_name(raw: &str) -> String {
    let cleaned: String = crate::shelf::clean_name(raw)
        .chars()
        // Marks that reorder text can make a program look like a picture.
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{061c}'))
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let mut cleaned = cleaned.trim_matches('.').trim().to_string();
    // File systems limit the name in bytes; keep the ending and room for " (n)".
    if cleaned.len() > 200 {
        let dot = cleaned.rfind('.').filter(|i| cleaned.len() - i <= 20);
        let ending = dot.map(|i| cleaned[i..].to_string()).unwrap_or_default();
        let mut cut = 200 - ending.len();
        while !cleaned.is_char_boundary(cut) {
            cut -= 1;
        }
        cleaned.truncate(cut);
        cleaned.push_str(&ending);
    }
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

/// The name of a device as shown to people.
fn safe_alias(raw: &str) -> String {
    if raw.trim().is_empty() {
        return "Unknown device".into();
    }
    safe_name(&raw.replace(['/', '\\'], " "))
        .chars()
        .take(60)
        .collect()
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring_provider::default_provider())
}

fn fingerprint_of(certificate: &[u8]) -> String {
    Sha256::digest(certificate)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect()
}

fn load_or_make_cert(dir: &Path) -> Result<(CertificateDer<'static>, Vec<u8>)> {
    let cert_p = dir.join("localsend-cert.der");
    let key_p = dir.join("localsend-key.der");
    if let (Ok(c), Ok(k)) = (std::fs::read(&cert_p), std::fs::read(&key_p)) {
        return Ok((CertificateDer::from(c), k));
    }
    std::fs::create_dir_all(dir)?;
    let ck = rcgen::generate_simple_self_signed(vec!["localsend".to_string()])?;
    let cert = ck.cert.der().to_vec();
    let key = ck.signing_key.serialize_der();
    // The certificate last: it is only used together with the key.
    let _ = std::fs::remove_file(&cert_p);
    crate::safefile::write_private(&key_p, &key)?;
    crate::safefile::write(&cert_p, &cert)?;
    Ok((CertificateDer::from(cert), key))
}

impl LocalSend {
    /// Get ready. Nothing listens until [`show_for`](Self::show_for) or
    /// [`look_around`](Self::look_around).
    pub async fn start(cfg: Config) -> Result<LocalSend> {
        let (certificate, key) = load_or_make_cert(&cfg.data_dir)?;
        std::fs::create_dir_all(&cfg.receive_dir)?;
        crate::receiving::tidy(&cfg.receive_dir);
        let port = match cfg.port {
            0 => std::net::TcpListener::bind(("0.0.0.0", 0))
                .and_then(|l| l.local_addr())
                .context("no free port")?
                .port(),
            p => p,
        };
        let (events, _) = broadcast::channel(crate::events::QUEUE);
        let inner = Arc::new(Inner {
            alias: Mutex::new(cfg.alias),
            model: cfg.model,
            device_type: cfg.device_type,
            receive_dir: cfg.receive_dir,
            fingerprint: fingerprint_of(&certificate),
            certificate,
            key,
            port: AtomicU16::new(port),
            peers: Default::default(),
            events,
            session: Default::default(),
            visible: Visibility::default(),
            looking: Visibility::default(),
            messages: AtomicBool::new(false),
            door: server::Door::new()?,
            closed: AtomicU64::new(0),
            announce: Notify::new(),
        });
        let ls = LocalSend { inner };
        ls.spawn_server()?;
        if cfg.discovery {
            ls.spawn_discovery();
        }
        Ok(ls)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LsEvent> {
        self.inner.events.subscribe()
    }

    pub fn port(&self) -> u16 {
        self.inner.port.load(Ordering::Relaxed)
    }

    pub fn fingerprint(&self) -> &str {
        &self.inner.fingerprint
    }

    /// Show this device to LocalSend users and let them offer files, for this long. Zero hides
    /// it at once and abandons whatever is going on.
    pub fn show_for(&self, time: Duration) {
        self.inner.visible.show_for(time);
        if time.is_zero() {
            self.close();
        } else {
            self.open();
            self.inner.announce.notify_one();
        }
    }

    /// Hide and wait until the port is closed and half-received files are gone.
    pub async fn stop(&self) {
        let done = self.inner.door.wait_closed();
        self.show_for(Duration::ZERO);
        let _: Result<(), oneshot::error::RecvError> = done.await;
    }

    fn close(&self) {
        self.inner.looking.show_for(Duration::ZERO);
        self.inner.closed.fetch_add(1, Ordering::SeqCst);
        self.inner.door.close();
        *self.inner.session.lock().unwrap() = None;
        self.inner.peers.lock().unwrap().clear();
        self.inner.announce.notify_one();
    }

    /// How long the device stays visible, `None` when it is not.
    pub fn visible_for(&self) -> Option<Duration> {
        self.inner.visible.left()
    }

    /// Find devices to send to. The others only answer an announcement, so they see this
    /// device's name; without [`show_for`](Self::show_for) they still cannot offer it anything.
    pub fn look_around(&self) {
        self.inner.looking.show_for(LOOK);
        self.open();
        self.inner.announce.notify_one();
    }

    /// Hand accepted messages over as [`LsEvent::Message`] instead of saving them as files.
    pub fn set_messages(&self, yes: bool) {
        self.inner.messages.store(yes, Ordering::Relaxed);
    }

    pub fn set_alias(&self, alias: &str) {
        *self.inner.alias.lock().unwrap() = alias.to_string();
    }

    /// LocalSend devices seen on the network lately.
    pub fn peers(&self) -> Vec<Peer> {
        let mut g = self.inner.peers.lock().unwrap();
        self.forget_silent(&mut g);
        let mut v: Vec<Peer> = g.values().cloned().collect();
        v.sort_by_key(|p| (p.alias.to_lowercase(), p.fingerprint.clone()));
        v
    }

    fn forget_silent(&self, peers: &mut HashMap<String, Peer>) {
        let ttl = if self.inner.visible.is_on() {
            PEER_TTL_VISIBLE
        } else {
            PEER_TTL
        };
        let cutoff = now_secs().saturating_sub(ttl.as_secs());
        peers.retain(|_, p| p.last_seen >= cutoff);
    }

    /// A peer at a known address (for devices multicast did not find).
    pub fn peer_at(&self, ip: IpAddr, port: u16, https: bool) -> Peer {
        Peer {
            fingerprint: String::new(),
            alias: ip.to_string(),
            model: None,
            device_type: "desktop".into(),
            ip: ip.to_string(),
            port,
            https,
            last_seen: now_secs(),
        }
    }

    fn info(&self, announce: Option<bool>) -> Info {
        Info {
            alias: self.inner.alias.lock().unwrap().clone(),
            version: version(),
            device_model: Some(self.inner.model.clone()),
            device_type: Some(self.inner.device_type.clone()),
            fingerprint: self.inner.fingerprint.clone(),
            port: Some(self.port()),
            protocol: Some("https".into()),
            download: Some(false),
            announce,
        }
    }

    fn add_peer(&self, ip: IpAddr, info: &Info) {
        let fingerprint = &info.fingerprint;
        if fingerprint.is_empty()
            || fingerprint.len() > 128
            || fingerprint.eq_ignore_ascii_case(&self.inner.fingerprint)
        {
            return;
        }
        let p = Peer {
            fingerprint: fingerprint.clone(),
            alias: safe_alias(&info.alias),
            model: info
                .device_model
                .as_ref()
                .map(|m| m.chars().take(60).collect()),
            device_type: info.device_type.clone().unwrap_or_else(|| "desktop".into()),
            ip: ip.to_string(),
            port: info.port.unwrap_or(PORT),
            https: info.protocol.as_deref() != Some("http"),
            last_seen: now_secs(),
        };
        let news = {
            let mut peers = self.inner.peers.lock().unwrap();
            self.forget_silent(&mut peers);
            if peers.len() >= MAX_PEERS && !peers.contains_key(fingerprint) {
                return;
            }
            let news = peers
                .get(fingerprint)
                .is_none_or(|o| o.alias != p.alias || o.ip != p.ip || o.port != p.port);
            peers.insert(fingerprint.clone(), p);
            news
        };
        if news {
            let _ = self.inner.events.send(LsEvent::Peers);
        }
    }

    /// The question on screen, so a restarted panel can show it again.
    pub fn pending(&self) -> Option<Pending> {
        let g = self.inner.session.lock().unwrap();
        g.as_ref().and_then(|s| s.question())
    }

    /// Read a message only for an open review dialog. Keep it out of Pending, logs and notifications.
    pub fn message_preview(&self, session: &str) -> Option<String> {
        self.inner
            .session
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|s| s.preview(session))
    }

    /// Answer a [`LsEvent::Incoming`].
    pub fn decide(&self, session: &str, accept: bool) -> Result<()> {
        let mut g = self.inner.session.lock().unwrap();
        g.as_mut()
            .and_then(|s| s.answer(session, accept))
            .context("this request is no longer open")
    }

    /// Something keeps the ports open.
    fn needed(&self) -> bool {
        self.inner.visible.is_on()
            || self.inner.looking.is_on()
            || self
                .inner
                .session
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|s| !s.stale())
    }
}
