//! Multicast announcements; others answer them over HTTP and so do we.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;

use super::{Info, LocalSend, LsEvent, PORT};

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
/// Also how often the others prove they are still there.
const EVERY: Duration = Duration::from_secs(30);

fn socket() -> Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(all(unix, not(any(target_os = "solaris", target_os = "illumos"))))]
    let _ = s.set_reuse_port(true);
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
    s.set_multicast_loop_v4(true)?;
    s.set_nonblocking(true)?;
    Ok(UdpSocket::from_std(s.into())?)
}

impl LocalSend {
    pub(super) fn spawn_discovery(&self) {
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                while !me.needed() {
                    me.inner.announce.notified().await;
                }
                match socket() {
                    Ok(s) => me.discover(Arc::new(s)).await,
                    Err(e) => {
                        tracing::warn!("LocalSend discovery is off: {e}");
                        me.inner.announce.notified().await;
                    }
                }
            }
        });
    }

    /// Until nothing needs the port any more.
    async fn discover(&self, socket: Arc<UdpSocket>) {
        let burst = || [100, 500, 2000].map(Duration::from_millis).into_iter();
        let mut soon = burst();
        let mut buf = vec![0u8; 16 * 1024];
        let mut answers = JoinSet::new();
        let mut answered: HashMap<IpAddr, Instant> = HashMap::new();
        let mut next = tokio::time::Instant::now() + soon.next().unwrap_or(EVERY);
        let mut check = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                _ = self.inner.announce.notified() => {
                    soon = burst();
                    next = tokio::time::Instant::now() + soon.next().unwrap_or(EVERY);
                }
                _ = tokio::time::sleep_until(next) => {
                    if let Ok(message) = serde_json::to_vec(&self.info(Some(true))) {
                        let _ = socket.send_to(&message, (GROUP, PORT)).await;
                    }
                    next = tokio::time::Instant::now() + soon.next().unwrap_or(EVERY);
                }
                _ = check.tick() => {}
                got = socket.recv_from(&mut buf) => {
                    let Ok((n, from)) = got else {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        continue;
                    };
                    let Ok(info) = serde_json::from_slice::<Info>(&buf[..n]) else {
                        continue;
                    };
                    if info.fingerprint.eq_ignore_ascii_case(&self.inner.fingerprint) {
                        continue;
                    }
                    self.add_peer(from.ip(), &info);
                    while answers.try_join_next().is_some() {}
                    answered.retain(|_, t| t.elapsed() < Duration::from_secs(5));
                    // A flood of announcements must not turn us into a flood of requests.
                    if info.announce != Some(true)
                        || !self.inner.visible.is_on()
                        || answered.contains_key(&from.ip())
                        || answers.len() >= 8
                    {
                        continue;
                    }
                    let known = self.inner.peers.lock().unwrap().get(&info.fingerprint).cloned();
                    if let Some(peer) = known {
                        answered.insert(from.ip(), Instant::now());
                        let me = self.clone();
                        answers.spawn(async move { me.register(&peer).await });
                    }
                }
            }
            if !self.needed() {
                return;
            }
            // Those who went away leave the list even if nobody announces.
            let gone = {
                let mut peers = self.inner.peers.lock().unwrap();
                let before = peers.len();
                self.forget_silent(&mut peers);
                peers.len() != before
            };
            if gone {
                let _ = self.inner.events.send(LsEvent::Peers);
            }
        }
    }
}
