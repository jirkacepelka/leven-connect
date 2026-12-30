//! The HTTPS side: anyone on the network may call, so everything has a limit.

use std::collections::HashMap;
use std::convert::Infallible;
use std::future::poll_fn;
use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::{oneshot, Notify};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;

use super::{safe_alias, safe_name, Info, LocalSend, LsEvent, LsFile, Pending, API, ASK_TIMEOUT};
use crate::receiving::{check_room, Receiving};

const MAX_CONNECTIONS: usize = 32;
const MAX_PER_ADDRESS: usize = 8;
/// Time for the handshake, the headers and a short request body.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// A transfer that stops moving is given up.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// A session nobody uploads to stops blocking others.
const SESSION_IDLE: Duration = Duration::from_secs(60);
const SMALL_BODY: usize = 64 * 1024;
const PREPARE_BODY: usize = 1024 * 1024;
const MAX_FILES: usize = 1000;
const MAX_MESSAGE: usize = 64 * 1024;
/// Kept free so that receiving cannot fill the disk to the last byte.
const RESERVE: u64 = 100 * 1024 * 1024;

type Reply = Response<Full<Bytes>>;

/// The listening port, which exists only while something needs it.
pub(super) struct Door {
    listener: Mutex<Option<TcpListener>>,
    changed: Notify,
    waiting: Mutex<Vec<oneshot::Sender<()>>>,
    runtime: Handle,
}

impl Door {
    pub fn new() -> Result<Door> {
        Ok(Door {
            listener: Mutex::new(None),
            changed: Notify::new(),
            waiting: Mutex::new(Vec::new()),
            runtime: Handle::try_current()?,
        })
    }

    /// The port is free again when this returns.
    pub fn close(&self) {
        self.listener.lock().unwrap().take();
        self.changed.notify_one();
    }

    /// Resolves once every connection of a closed door has ended.
    pub fn wait_closed(&self) -> oneshot::Receiver<()> {
        let (done, wait) = oneshot::channel();
        self.waiting.lock().unwrap().push(done);
        wait
    }
}

fn listen(port: u16) -> std::io::Result<std::net::TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    // On Windows this would let two programs share the port.
    #[cfg(unix)]
    s.set_reuse_address(true)?;
    s.bind(&std::net::SocketAddr::from(([0, 0, 0, 0], port)).into())?;
    s.listen(64)?;
    s.set_nonblocking(true)?;
    Ok(s.into())
}

struct FileState {
    name: String,
    size: u64,
    token: String,
    busy: bool,
    done: bool,
}

enum Stage {
    Asking {
        question: Pending,
        preview: Option<String>,
        answer: Option<oneshot::Sender<bool>>,
    },
    Receiving {
        files: HashMap<String, FileState>,
    },
}

pub(super) struct Session {
    id: String,
    ip: IpAddr,
    from: String,
    stage: Stage,
    touched: Instant,
}

impl Session {
    pub fn preview(&self, id: &str) -> Option<String> {
        match &self.stage {
            Stage::Asking {
                preview,
                answer: Some(_),
                ..
            } if self.id == id => preview.clone(),
            _ => None,
        }
    }

    pub fn question(&self) -> Option<Pending> {
        match &self.stage {
            Stage::Asking { question, .. } => Some(question.clone()),
            _ => None,
        }
    }

    pub fn answer(&mut self, id: &str, yes: bool) -> Option<()> {
        match &mut self.stage {
            Stage::Asking { answer, .. } if self.id == id => answer.take().map(|a| {
                let _ = a.send(yes);
            }),
            _ => None,
        }
    }

    pub fn stale(&self) -> bool {
        match &self.stage {
            Stage::Asking { .. } => false,
            Stage::Receiving { files } => {
                !files.values().any(|f| f.busy) && self.touched.elapsed() > SESSION_IDLE
            }
        }
    }

    /// Accepted, but the same device starts over.
    fn given_up_by(&self, ip: IpAddr) -> bool {
        matches!(&self.stage, Stage::Receiving { files } if self.ip == ip && !files.values().any(|f| f.busy))
    }
}

/// One of the few connections an address may hold.
struct Slot(Arc<Mutex<HashMap<IpAddr, usize>>>, IpAddr);

impl Drop for Slot {
    fn drop(&mut self) {
        let mut open = self.0.lock().unwrap();
        if let Some(n) = open.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.1);
            }
        }
    }
}

impl LocalSend {
    /// Listen, unless it does already.
    pub(super) fn open(&self) {
        let mut door = self.inner.door.listener.lock().unwrap();
        if door.is_some() {
            return;
        }
        let _runtime = self.inner.door.runtime.enter();
        // Another LocalSend app may hold the usual port; the announcement carries ours.
        let listener = listen(self.port())
            .or_else(|_| listen(0))
            .and_then(TcpListener::from_std);
        match listener {
            Ok(l) => {
                if let Ok(address) = l.local_addr() {
                    self.inner.port.store(address.port(), Ordering::Relaxed);
                }
                *door = Some(l);
                self.inner.door.changed.notify_one();
            }
            Err(e) => tracing::warn!("LocalSend cannot listen: {e}"),
        }
    }

    pub(super) fn spawn_server(&self) -> Result<()> {
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(self.inner.key.clone()));
        let mut tls = rustls::ServerConfig::builder_with_provider(super::provider())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(vec![self.inner.certificate.clone()], key)?;
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        let me = self.clone();
        tokio::spawn(async move { me.serve(acceptor).await });
        Ok(())
    }

    async fn serve(self, acceptor: TlsAcceptor) {
        let open: Arc<Mutex<HashMap<IpAddr, usize>>> = Default::default();
        let mut connections = JoinSet::new();
        let mut closed = 0;
        let mut check = tokio::time::interval(Duration::from_millis(500));
        loop {
            let listening = self.inner.door.listener.lock().unwrap().is_some();
            let accept = poll_fn(|cx| match &*self.inner.door.listener.lock().unwrap() {
                Some(l) => l.poll_accept(cx),
                None => Poll::Pending,
            });
            let accepted = tokio::select! {
                a = accept => Some(a),
                _ = self.inner.door.changed.notified() => None,
                _ = check.tick(), if listening => None,
            };
            let now = self.inner.closed.load(Ordering::SeqCst);
            let expired = {
                // Held so that showing again cannot slip between the check and the close.
                let mut listener = self.inner.door.listener.lock().unwrap();
                let expired = !self.needed();
                if expired {
                    listener.take();
                }
                expired
            };
            let ended = now != closed || expired;
            if ended {
                closed = now;
                // Returns only once every half file is gone.
                connections.shutdown().await;
            }
            if ended || self.inner.door.listener.lock().unwrap().is_none() {
                for done in self.inner.door.waiting.lock().unwrap().drain(..) {
                    let _ = done.send(());
                }
            }
            let Some(accepted) = accepted else { continue };
            let Ok((socket, address)) = accepted else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            while connections.try_join_next().is_some() {}
            let ip = address.ip();
            {
                let mut open = open.lock().unwrap();
                if connections.len() >= MAX_CONNECTIONS
                    || open.get(&ip).copied().unwrap_or(0) >= MAX_PER_ADDRESS
                {
                    continue;
                }
                *open.entry(ip).or_default() += 1;
            }
            let slot = Slot(open.clone(), ip);
            let (me, acceptor) = (self.clone(), acceptor.clone());
            connections.spawn(async move {
                let _slot = slot;
                let handshake = tokio::time::timeout(REQUEST_TIMEOUT, acceptor.accept(socket));
                let Ok(Ok(tls)) = handshake.await else {
                    return;
                };
                let service = service_fn(move |request| {
                    let me = me.clone();
                    async move { Ok::<_, Infallible>(me.route(request, ip).await) }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(REQUEST_TIMEOUT)
                    .max_buf_size(64 * 1024)
                    .serve_connection(TokioIo::new(tls), service)
                    .await;
            });
        }
    }

    async fn route(&self, request: Request<Incoming>, ip: IpAddr) -> Reply {
        let Some(rest) = request.uri().path().strip_prefix(API).map(str::to_owned) else {
            return status(StatusCode::NOT_FOUND);
        };
        let query = request.uri().query().unwrap_or_default().to_owned();
        match (request.method(), rest.as_str()) {
            (&Method::GET, "/info") => self.about(),
            (&Method::POST, "/register") => {
                match read::<Info>(request.into_body(), SMALL_BODY).await {
                    Ok(info) => {
                        self.add_peer(ip, &info);
                        self.about()
                    }
                    Err(code) => status(code),
                }
            }
            (&Method::POST, "/prepare-upload") => {
                if !self.inner.visible.is_on() {
                    return status(StatusCode::FORBIDDEN);
                }
                match read::<Prepare>(request.into_body(), PREPARE_BODY).await {
                    Ok(p) => self.prepare(p, ip).await,
                    Err(code) => status(code),
                }
            }
            (&Method::POST, "/upload") => self.upload(request.into_body(), &query, ip).await,
            (&Method::POST, "/cancel") => {
                let id = parameter(&query, "sessionId").unwrap_or_default();
                let mut session = self.inner.session.lock().unwrap();
                if session.as_ref().is_some_and(|s| s.id == id && s.ip == ip) {
                    let accepted = session.take().is_some_and(|s| s.question().is_none());
                    drop(session);
                    if accepted {
                        let _ = self.inner.events.send(LsEvent::Done { session: id.into() });
                    }
                }
                status(StatusCode::OK)
            }
            _ => status(StatusCode::NOT_FOUND),
        }
    }

    /// Who we are, told only while visible.
    fn about(&self) -> Reply {
        if !self.inner.visible.is_on() {
            return status(StatusCode::FORBIDDEN);
        }
        json(serde_json::to_value(self.info(None)).unwrap_or_default())
    }

    async fn prepare(&self, p: Prepare, ip: IpAddr) -> Reply {
        if p.files.is_empty() || p.files.len() > MAX_FILES || p.files.keys().any(|k| k.len() > 200)
        {
            return status(StatusCode::BAD_REQUEST);
        }
        let from = safe_alias(&p.info.alias);
        let Some(size) = p
            .files
            .values()
            .try_fold(0u64, |sum, f| sum.checked_add(f.size))
        else {
            return status(StatusCode::BAD_REQUEST);
        };
        // A message carries its whole text in the description.
        let text = match p.files.values().next() {
            Some(f)
                if p.files.len() == 1
                    && f.file_type.starts_with("text")
                    && self.inner.messages.load(Ordering::Relaxed) =>
            {
                f.preview.clone().filter(|t| t.len() <= MAX_MESSAGE)
            }
            _ => None,
        };
        if text.is_none()
            && check_room(&self.inner.receive_dir, size.saturating_add(RESERVE)).is_err()
        {
            let _ = self.inner.events.send(LsEvent::NoSpace { from });
            return status(StatusCode::INTERNAL_SERVER_ERROR);
        }
        let mut shown: Vec<LsFile> = p
            .files
            .iter()
            .map(|(id, f)| LsFile {
                id: id.clone(),
                name: safe_name(&f.file_name),
                size: f.size,
            })
            .collect();
        shown.sort_by_key(|f| (f.name.to_lowercase(), f.id.clone()));
        let id = super::rand_hex(16);
        let question = Pending {
            session: id.clone(),
            from: from.clone(),
            files: shown.clone(),
            message: text.is_some(),
        };
        let (sender, answer) = oneshot::channel();
        {
            let mut session = self.inner.session.lock().unwrap();
            if session
                .as_ref()
                .is_some_and(|s| !s.stale() && !s.given_up_by(ip))
            {
                return status(StatusCode::CONFLICT);
            }
            *session = Some(Session {
                id: id.clone(),
                ip,
                from: from.clone(),
                stage: Stage::Asking {
                    question,
                    preview: text.clone(),
                    answer: Some(sender),
                },
                touched: Instant::now(),
            });
        }
        let mut asked = Asked {
            ls: self,
            id: id.clone(),
            from: from.clone(),
            closed: self.inner.closed.load(Ordering::SeqCst),
            answered: false,
        };
        let _ = self.inner.events.send(LsEvent::Incoming {
            session: id.clone(),
            from: from.clone(),
            files: shown,
        });
        let yes = match tokio::time::timeout(ASK_TIMEOUT, answer).await {
            Ok(Ok(yes)) => {
                asked.answered = true;
                yes
            }
            _ => return status(StatusCode::FORBIDDEN),
        };
        let mut session = self.inner.session.lock().unwrap();
        let Some(s) = session.as_mut().filter(|s| s.id == id) else {
            return status(StatusCode::FORBIDDEN);
        };
        if !yes {
            *session = None;
            return status(StatusCode::FORBIDDEN);
        }
        if let Some(text) = text {
            *session = None;
            let _ = self.inner.events.send(LsEvent::Message { from, text });
            return status(StatusCode::NO_CONTENT);
        }
        let files: HashMap<String, FileState> = p
            .files
            .into_iter()
            .map(|(key, f)| {
                let state = FileState {
                    name: safe_name(&f.file_name),
                    size: f.size,
                    token: super::rand_hex(16),
                    busy: false,
                    done: false,
                };
                (key, state)
            })
            .collect();
        let tokens: HashMap<&str, &str> = files
            .iter()
            .map(|(k, f)| (k.as_str(), f.token.as_str()))
            .collect();
        let reply = json(serde_json::json!({ "sessionId": id, "files": tokens }));
        s.stage = Stage::Receiving { files };
        s.touched = Instant::now();
        reply
    }

    fn has_session(&self, id: &str) -> bool {
        let session = self.inner.session.lock().unwrap();
        session.as_ref().is_some_and(|s| s.id == id)
    }

    async fn upload(&self, mut body: Incoming, query: &str, ip: IpAddr) -> Reply {
        let (Some(id), Some(key), Some(token)) = (
            parameter(query, "sessionId"),
            parameter(query, "fileId"),
            parameter(query, "token"),
        ) else {
            return status(StatusCode::BAD_REQUEST);
        };
        let (name, size, from) = {
            let mut session = self.inner.session.lock().unwrap();
            let Some(s) = session.as_mut().filter(|s| s.id == id && s.ip == ip) else {
                return status(StatusCode::FORBIDDEN);
            };
            let from = s.from.clone();
            let Stage::Receiving { files } = &mut s.stage else {
                return status(StatusCode::FORBIDDEN);
            };
            let Some(f) = files.get_mut(key).filter(|f| f.token == token && !f.done) else {
                return status(StatusCode::FORBIDDEN);
            };
            if f.busy {
                return status(StatusCode::CONFLICT);
            }
            f.busy = true;
            (f.name.clone(), f.size, from)
        };
        let mut busy = Busy {
            ls: self,
            session: id.to_owned(),
            file: key.to_owned(),
            done: false,
        };
        let result: Result<std::path::PathBuf> = async {
            let mut part = Receiving::begin(&self.inner.receive_dir, &name, size).await?;
            let mut got = 0u64;
            loop {
                let frame = tokio::time::timeout(STALL_TIMEOUT, body.frame()).await?;
                let Some(frame) = frame else { break };
                let frame = frame?;
                // Cancelled by the sender meanwhile.
                if !self.has_session(id) {
                    return Err(anyhow!("cancelled"));
                }
                if let Some(data) = frame.data_ref() {
                    got = got.saturating_add(data.len() as u64);
                    if got > size {
                        return Err(anyhow!("more data than announced"));
                    }
                    part.file.write_all(data).await?;
                }
            }
            if got != size {
                return Err(anyhow!("the file ended early"));
            }
            part.file.flush().await?;
            part.finish().await
        }
        .await;
        match result {
            Ok(path) => {
                busy.done = true;
                let all = busy.release();
                let _ = self.inner.events.send(LsEvent::Received {
                    from,
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    path: path.to_string_lossy().into_owned(),
                    size,
                });
                if all {
                    let _ = self.inner.events.send(LsEvent::Done { session: id.into() });
                }
                status(StatusCode::OK)
            }
            Err(e) => {
                tracing::warn!("LocalSend upload failed: {e:#}");
                let full = e.chain().any(|c| {
                    c.downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull)
                });
                if full {
                    let _ = self.inner.events.send(LsEvent::NoSpace { from });
                }
                status(StatusCode::INTERNAL_SERVER_ERROR)
            }
        }
    }
}

/// Ends the question also when the sender hangs up before the answer.
struct Asked<'a> {
    ls: &'a LocalSend,
    id: String,
    from: String,
    closed: u64,
    answered: bool,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        let inner = &self.ls.inner;
        {
            let mut session = inner.session.lock().unwrap();
            if session.as_ref().is_some_and(|s| s.id == self.id) {
                *session = None;
            }
        }
        // Not when the user turned everything off.
        if inner.closed.load(Ordering::SeqCst) == self.closed {
            let _ = inner.events.send(LsEvent::Missed {
                session: self.id.clone(),
                from: self.from.clone(),
            });
        }
    }
}

/// Frees the file for another try unless it arrived.
struct Busy<'a> {
    ls: &'a LocalSend,
    session: String,
    file: String,
    done: bool,
}

impl Busy<'_> {
    /// True when this was the last file of the session.
    fn release(&mut self) -> bool {
        let file = std::mem::take(&mut self.file);
        let mut session = self.ls.inner.session.lock().unwrap();
        let Some(s) = session.as_mut().filter(|s| s.id == self.session) else {
            return false;
        };
        s.touched = Instant::now();
        let Stage::Receiving { files } = &mut s.stage else {
            return false;
        };
        let Some(f) = files.get_mut(&file) else {
            return false;
        };
        (f.busy, f.done) = (false, self.done);
        let all = files.values().all(|f| f.done);
        if all {
            *session = None;
        }
        all
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

#[derive(Deserialize)]
struct Prepare {
    info: Info,
    files: HashMap<String, Meta>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    file_name: String,
    size: u64,
    #[serde(default)]
    file_type: String,
    #[serde(default)]
    preview: Option<String>,
}

fn status(code: StatusCode) -> Reply {
    Response::builder()
        .status(code)
        .body(Full::default())
        .unwrap_or_default()
}

fn json(value: serde_json::Value) -> Reply {
    Response::builder()
        .header("content-type", "application/json")
        .body(Full::new(value.to_string().into()))
        .unwrap_or_default()
}

async fn read<T: DeserializeOwned>(body: Incoming, limit: usize) -> Result<T, StatusCode> {
    let body = tokio::time::timeout(REQUEST_TIMEOUT, Limited::new(body, limit).collect())
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
    serde_json::from_slice(&body.to_bytes()).map_err(|_| StatusCode::BAD_REQUEST)
}

fn parameter<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == key))
        .map(|(_, v)| v)
}
