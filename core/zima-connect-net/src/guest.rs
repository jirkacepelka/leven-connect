//! Opt-in, receive-only browser drop on a trusted LAN. No pairing or account access.
use crate::{receiving, Event, Node, Share};
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Incoming, header, server::conn::http1, service::service_fn, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{
    io::AsyncWriteExt,
    net::TcpListener,
    sync::Semaphore,
    task::{JoinHandle, JoinSet},
    time::Instant,
};

#[derive(serde::Serialize)]
pub struct GuestLink {
    pub url: String,
    pub seconds: u64,
}

// Some monotonic clocks pause in suspend. Never extend the link on sleep or clock rollback.
#[derive(Clone, Copy)]
struct Deadline {
    monotonic: Instant,
    wall: SystemTime,
}

impl Deadline {
    fn remaining(self) -> Duration {
        self.monotonic
            .saturating_duration_since(Instant::now())
            .min(
                self.wall
                    .duration_since(SystemTime::now())
                    .unwrap_or_default(),
            )
    }
    async fn wait(self) {
        loop {
            let left = self.remaining();
            if left.is_zero() {
                return;
            }
            tokio::time::sleep(left.min(Duration::from_secs(1))).await;
        }
    }
}

pub(super) struct Session {
    url: String,
    until: Deadline,
    task: JoinHandle<()>,
}

impl Node {
    pub async fn guest_status(&self) -> Option<GuestLink> {
        let mut slot = self.inner.guest.lock().await;
        let s = slot.as_ref()?;
        let left = s.until.remaining();
        if left.is_zero() || s.task.is_finished() {
            if let Some(old) = slot.take() {
                old.task.abort();
            }
            return None;
        }
        Some(GuestLink {
            url: s.url.clone(),
            seconds: left.as_secs_f64().ceil() as u64,
        })
    }

    pub async fn stop_guest(&self) {
        let mut slot = self.inner.guest.lock().await;
        if let Some(old) = slot.take() {
            old.task.abort();
            let _ = old.task.await;
        }
    }

    pub async fn start_guest(&self, seconds: u64) -> Result<GuestLink> {
        ensure!(
            matches!(seconds, 300 | 600 | 1800 | 3600),
            "Choose a link duration"
        );
        // Ask the OS which local address it would route from. No datagram is sent.
        let route = UdpSocket::bind("0.0.0.0:0")?;
        route.connect("192.0.2.1:80")?;
        let SocketAddr::V4(addr) = route.local_addr()? else {
            anyhow::bail!("Join a Wi-Fi network first")
        };
        ensure!(
            addr.ip().is_private(),
            "Connect to a trusted private network first"
        );
        self.listen_guest(*addr.ip(), Duration::from_secs(seconds))
            .await
    }

    async fn listen_guest(&self, ip: Ipv4Addr, duration: Duration) -> Result<GuestLink> {
        ensure!(
            self.inner.interactive,
            "Guest links require manual approval"
        );
        let mut slot = self.inner.guest.lock().await;
        let listener = TcpListener::bind((ip, 0)).await?;
        let addr = listener.local_addr()?;
        let key = B64.encode(rand::random::<[u8; 32]>());
        let url = format!("http://{addr}/#{key}");
        let until = Deadline {
            monotonic: Instant::now() + duration,
            wall: SystemTime::now() + duration,
        };
        let server = Arc::new(DropBox {
            node: self.clone(),
            until,
            host: addr.to_string(),
            auth: format!("Bearer {key}"),
            offers: Semaphore::new(3),
        });
        if let Some(old) = slot.take() {
            old.task.abort();
            let _ = old.task.await;
        }
        let task = tokio::spawn(async move {
            let mut active = JoinSet::new();
            let expiration = until.wait();
            tokio::pin!(expiration);
            loop {
                tokio::select! {
                    biased;
                    _ = &mut expiration => break,
                    Some(_) = active.join_next(), if !active.is_empty() => (),
                    result = listener.accept(), if active.len() < 12 => {
                        let Ok((socket,peer)) = result else { break };
                        let SocketAddr::V4(remote) = peer else {continue};
                        if !remote.ip().is_private() && !remote.ip().is_loopback() {continue}
                        let receiver = server.clone();
                        active.spawn(async move {
                            let service = service_fn(move |request| {
                                let r = receiver.clone();
                                async move { Ok::<_,Infallible>(r.respond(request,peer).await) }
                            });
                            let _ = http1::Builder::new().keep_alive(false).timer(TokioTimer::new())
                                .header_read_timeout(Duration::from_secs(8))
                                .serve_connection(TokioIo::new(socket),service).await;
                        });
                    }
                }
            }
        });
        *slot = Some(Session {
            url: url.clone(),
            until,
            task,
        });
        Ok(GuestLink {
            url,
            seconds: duration.as_secs(),
        })
    }
}

struct DropBox {
    node: Node,
    until: Deadline,
    host: String,
    auth: String,
    offers: Semaphore,
}

const LIMIT: u64 = 64 * 1024 * 1024;
type Reply = Response<Full<Bytes>>;
fn reply(status: u16, text: &'static str) -> Reply {
    Response::builder().status(status)
        .header(header::CONTENT_TYPE,if status==200 {"text/html; charset=utf-8"} else {"text/plain; charset=utf-8"})
        .header("Content-Security-Policy","default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
        .header("Cache-Control","no-store").header("Referrer-Policy","no-referrer")
        .header("X-Content-Type-Options","nosniff")
        .body(Full::new(Bytes::from_static(text.as_bytes()))).unwrap()
}

impl DropBox {
    async fn respond(&self, req: Request<Incoming>, peer: SocketAddr) -> Reply {
        if self.until.remaining().is_zero() {
            return reply(410, "Link expired.");
        }
        let field = |key: &str| {
            req.headers()
                .get(key)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
        };
        if field("host") != self.host || req.uri().query().is_some() {
            return reply(400, "Invalid address.");
        }
        if req.method() == "GET" && req.uri().path() == "/" {
            return reply(200, include_str!("guest.html"));
        }
        if req.method() != "POST" || field("authorization") != self.auth {
            return reply(403, "Ask for a new link.");
        }
        let Ok(_permit) = self.offers.try_acquire() else {
            return reply(429, "Busy. Try again shortly.");
        };
        let Ok(size) = field("content-length").parse::<u64>() else {
            return reply(411, "Missing length.");
        };
        let from_name = format!("Guest · {}", peer.ip());
        let from = format!("guest-{}", peer.ip());
        let offer = match req.uri().path() {
            "/text" => {
                if size > 16384 {
                    return reply(413, "Text exceeds 16 KiB.");
                }
                let Ok(Ok(data)) = tokio::time::timeout(
                    Duration::from_secs(12),
                    Limited::new(req.into_body(), 16384).collect(),
                )
                .await
                else {
                    return reply(400, "Incomplete text.");
                };
                let Ok(value) = String::from_utf8(data.to_bytes().to_vec()) else {
                    return reply(400, "Invalid text.");
                };
                if value.trim().is_empty() || value.contains('\0') {
                    return reply(400, "Enter text or a link.");
                }
                let share = if value.starts_with("https://") || value.starts_with("http://") {
                    Share::Link { value }
                } else {
                    Share::Text { value }
                };
                return match self.node.consent(&from, &from_name, share).await {
                    Ok(()) => reply(201, "Accepted."),
                    Err(_) => reply(409, "Declined or timed out."),
                };
            }
            "/file" => {
                if size > LIMIT {
                    return reply(413, "File exceeds 64 MiB.");
                }
                let Some(name) = B64
                    .decode(field("x-file-name"))
                    .ok()
                    .and_then(|b| String::from_utf8(b).ok())
                else {
                    return reply(400, "Invalid file name.");
                };
                if name.is_empty() || name.len() > 240 || name != receiving::clean(&name) {
                    return reply(400, "Rename the file and try again.");
                }
                name
            }
            _ => return reply(404, "Unknown request."),
        };
        let share = Share::File {
            name: offer.clone(),
            size,
            preview: None,
        };
        if self.node.consent(&from, &from_name, share).await.is_err() {
            return reply(409, "Declined or timed out.");
        }
        let save = async {
            let mut part =
                receiving::Receiving::begin(&self.node.inner.cfg.download_dir, &offer, size)
                    .await?;
            let mut data = Limited::new(req.into_body(), size as usize);
            let mut left = size;
            while let Some(frame) = data.frame().await {
                let frame = frame.map_err(|_| anyhow::anyhow!("Incomplete upload"))?;
                if let Ok(chunk) = frame.into_data() {
                    part.file.write_all(&chunk).await?;
                    left -= chunk.len() as u64;
                }
            }
            ensure!(left == 0, "Incomplete upload");
            part.file.flush().await?;
            ensure!(!self.until.remaining().is_zero(), "Link expired");
            part.finish().await
        };
        let Ok(Ok(path)) = tokio::time::timeout(Duration::from_secs(180), save).await else {
            return reply(500, "Could not save this file.");
        };
        let _ = self.node.inner.events.send(Event::FileReceived {
            from,
            from_name,
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: path.to_string_lossy().into_owned(),
            size,
        });
        reply(201, "File received.")
    }
}

#[cfg(test)]
mod tests;
