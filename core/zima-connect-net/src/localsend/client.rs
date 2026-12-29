//! Calling another LocalSend device: it demands our certificate, we pin its fingerprint.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use bytes::Bytes;
use futures_util::TryStreamExt;
use http_body_util::{combinators::BoxBody, BodyExt, Full, Limited, StreamBody};
use hyper::body::Frame;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::task::JoinSet;

use super::{LocalSend, Peer, SendError, SendFailure, API};

type Body = BoxBody<Bytes, std::io::Error>;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The person on the other side has to notice and answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(90);

/// The certificate must be the announced one. A peer added by address announced none.
#[derive(Debug)]
struct Pinned(Arc<CryptoProvider>, String);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if self.1.is_empty() || super::fingerprint_of(certificate).eq_ignore_ascii_case(&self.1) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ))
        }
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn failure(reason: SendFailure, message: String) -> anyhow::Error {
    SendError { reason, message }.into()
}

fn unreachable(peer: &Peer) -> anyhow::Error {
    failure(
        SendFailure::Unreachable,
        format!("{} did not answer", peer.alias),
    )
}

fn refused(peer: &Peer, status: StatusCode) -> anyhow::Error {
    let name = &peer.alias;
    match status {
        StatusCode::FORBIDDEN => {
            failure(SendFailure::Declined, format!("{name} declined the files"))
        }
        StatusCode::UNAUTHORIZED => failure(
            SendFailure::NeedsPin,
            format!("{name} needs a PIN, which is not supported yet"),
        ),
        StatusCode::CONFLICT => failure(
            SendFailure::Busy,
            format!("{name} is busy with another transfer"),
        ),
        s => failure(SendFailure::Stopped, format!("{name} answered with {s}")),
    }
}

fn unreadable(path: &Path, e: std::io::Error) -> anyhow::Error {
    let reason = match e.kind() {
        std::io::ErrorKind::NotFound => SendFailure::FileGone,
        _ => SendFailure::FileUnreadable,
    };
    failure(reason, format!("could not read {}: {e}", path.display()))
}

fn full(bytes: Vec<u8>) -> (Body, u64) {
    let length = bytes.len() as u64;
    let body = Full::new(Bytes::from(bytes)).map_err(|e| match e {});
    (body.boxed(), length)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accepted {
    session_id: String,
    files: HashMap<String, String>,
}

/// Tells the other side to drop the session unless the transfer ran to its end.
struct Unfinished {
    ls: LocalSend,
    peer: Peer,
    session: Option<String>,
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let (ls, peer) = (self.ls.clone(), self.peer.clone());
            runtime.spawn(async move {
                let (body, length) = full(Vec::new());
                let path = format!("{API}/cancel?sessionId={session}");
                let limit = Some(Duration::from_secs(5));
                let _ = ls.request(&peer, &path, body, length, limit).await;
            });
        }
    }
}

impl LocalSend {
    async fn request(
        &self,
        peer: &Peer,
        path_and_query: &str,
        body: Body,
        length: u64,
        timeout: Option<Duration>,
    ) -> Result<(StatusCode, Bytes)> {
        let ip: IpAddr = peer.ip.parse().map_err(|_| unreachable(peer))?;
        let request = Request::builder()
            .method(Method::POST)
            .uri(path_and_query)
            .header("host", format!("{}:{}", peer.ip, peer.port))
            .header("content-type", "application/json")
            .header("content-length", length)
            .body(body)?;
        let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((ip, peer.port)))
            .await
            .map_err(|_| unreachable(peer))?
            .map_err(|_| unreachable(peer))?;
        let exchange = async {
            if !peer.https {
                return over(TokioIo::new(tcp), request).await;
            }
            let provider = super::provider();
            let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(self.inner.key.clone()));
            let mut tls = rustls::ClientConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()?
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(Pinned(
                    provider,
                    peer.fingerprint.clone(),
                )))
                .with_client_auth_cert(vec![self.inner.certificate.clone()], key)?;
            tls.alpn_protocols = vec![b"http/1.1".to_vec()];
            let stream = tokio_rustls::TlsConnector::from(Arc::new(tls))
                .connect(ServerName::IpAddress(ip.into()), tcp)
                .await
                .map_err(|_| unreachable(peer))?;
            over(TokioIo::new(stream), request).await
        };
        match timeout {
            Some(t) => tokio::time::timeout(t, exchange)
                .await
                .map_err(|_| unreachable(peer))?,
            None => exchange.await,
        }
    }

    /// Answer an announcement over HTTP, as the protocol says.
    pub(super) async fn register(&self, peer: &Peer) {
        let Ok(body) = serde_json::to_vec(&self.info(None)) else {
            return;
        };
        let (body, length) = full(body);
        let limit = Some(Duration::from_secs(10));
        let _ = self
            .request(peer, &format!("{API}/register"), body, length, limit)
            .await;
    }

    /// Asks the other side; `None` when there is nothing to upload.
    async fn offer(&self, peer: &Peer, files: serde_json::Value) -> Result<Option<Accepted>> {
        let body = serde_json::json!({ "info": self.info(None), "files": files });
        let (body, length) = full(serde_json::to_vec(&body)?);
        let path = format!("{API}/prepare-upload");
        let (status, answer) = self
            .request(peer, &path, body, length, Some(ANSWER_TIMEOUT))
            .await?;
        match status {
            StatusCode::OK => serde_json::from_slice(&answer)
                .map(Some)
                .map_err(|_| refused(peer, status)),
            StatusCode::NO_CONTENT => Ok(None),
            other => Err(refused(peer, other)),
        }
    }

    /// Send files to a LocalSend device. Returns once everything arrived (or it was refused).
    /// Dropping the future cancels the transfer.
    pub async fn send(&self, peer: &Peer, paths: &[PathBuf]) -> Result<()> {
        self.send_with_progress(peer, paths, |_| {}).await
    }

    /// Like [`send`](Self::send); `progress` gets the number of files already there.
    pub async fn send_with_progress(
        &self,
        peer: &Peer,
        paths: &[PathBuf],
        progress: impl Fn(usize),
    ) -> Result<()> {
        let mut described = serde_json::Map::new();
        let mut order = Vec::new();
        for path in paths {
            let meta = tokio::fs::metadata(path)
                .await
                .map_err(|e| unreadable(path, e))?;
            if !meta.is_file() {
                return Err(failure(
                    SendFailure::FileUnreadable,
                    format!("{} is not a file", path.display()),
                ));
            }
            let id = super::rand_hex(8);
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            described.insert(
                id.clone(),
                serde_json::json!({
                    "id": id,
                    "fileName": name.unwrap_or_else(|| "file".into()),
                    "size": meta.len(),
                    "fileType": mime_guess::from_path(path).first_or_octet_stream().to_string(),
                }),
            );
            order.push((id, path, meta.len()));
        }
        if order.is_empty() {
            return Err(anyhow!("nothing to send"));
        }
        let Some(accepted) = self.offer(peer, described.into()).await? else {
            return Ok(());
        };
        let mut unfinished = Unfinished {
            ls: self.clone(),
            peer: peer.clone(),
            session: Some(accepted.session_id.clone()),
        };
        for (i, (id, path, size)) in order.into_iter().enumerate() {
            progress(i);
            let Some(token) = accepted.files.get(&id) else {
                continue;
            };
            let file = tokio::fs::File::open(path)
                .await
                .map_err(|e| unreadable(path, e))?;
            // Never more than announced, even if the file grew.
            let stream = tokio_util::io::ReaderStream::new(file.take(size));
            let body: Body = StreamBody::new(stream.map_ok(Frame::data)).boxed();
            let query = format!(
                "{API}/upload?sessionId={}&fileId={id}&token={token}",
                accepted.session_id
            );
            let (status, _) = self.request(peer, &query, body, size, None).await?;
            if status != StatusCode::OK {
                return Err(refused(peer, status));
            }
        }
        unfinished.session = None;
        Ok(())
    }

    /// Send a message; the other side shows it instead of saving a file.
    pub async fn send_text(&self, peer: &Peer, text: &str) -> Result<()> {
        let id = super::rand_hex(8);
        let files = serde_json::json!({ &id: {
            "id": id,
            "fileName": format!("{id}.txt"),
            "size": text.len(),
            "fileType": "text/plain",
            "preview": text,
        }});
        let Some(accepted) = self.offer(peer, files).await? else {
            return Ok(());
        };
        // A receiver that wants the text as a file.
        if let Some(token) = accepted.files.get(&id) {
            let (body, length) = full(text.as_bytes().to_vec());
            let query = format!(
                "{API}/upload?sessionId={}&fileId={id}&token={token}",
                accepted.session_id
            );
            let (status, _) = self
                .request(peer, &query, body, length, Some(ANSWER_TIMEOUT))
                .await?;
            if status != StatusCode::OK {
                return Err(refused(peer, status));
            }
        }
        Ok(())
    }
}

async fn over<T>(io: TokioIo<T>, request: Request<Body>) -> Result<(StatusCode, Bytes)>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io).await?;
    // Ends with this future, so cancelling really closes the connection.
    let mut driver = JoinSet::new();
    driver.spawn(async move {
        let _ = connection.await;
    });
    let response = sender.send_request(request).await?;
    let status = response.status();
    let body = Limited::new(response.into_body(), 1024 * 1024)
        .collect()
        .await
        .map_err(|e| anyhow!("unreadable answer: {e}"))?
        .to_bytes();
    Ok((status, body))
}
