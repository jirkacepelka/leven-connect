use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use zima_connect_net::localsend::{Config, LocalSend, LsEvent, SendError, SendFailure};

fn fresh(test: &str) -> PathBuf {
    let tmp = std::env::temp_dir().join(format!("zc-ls-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    tmp
}

async fn node(dir: &std::path::Path, name: &str) -> LocalSend {
    LocalSend::start(Config {
        data_dir: dir.join(name).join("data"),
        receive_dir: dir.join(name).join("in"),
        alias: name.into(),
        model: "test".into(),
        device_type: "desktop".into(),
        port: 0,
        discovery: false,
    })
    .await
    .unwrap()
}

/// Two nodes speak the LocalSend protocol: ask, accept, upload; and a refusal.
#[tokio::test(flavor = "multi_thread")]
async fn send_and_receive() {
    let tmp = std::env::temp_dir().join(format!("zc-ls-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp); // left over from a process with the same number
    let a = node(&tmp, "alice").await;
    let b = node(&tmp, "bob").await;
    let peer = a.peer_at("127.0.0.1".parse().unwrap(), b.port(), true);
    b.show_for(Duration::from_secs(60));

    let src = tmp.join("hello.txt");
    std::fs::create_dir_all(&tmp).unwrap();
    let payload = "hello localsend\n".repeat(50_000); // ~800 KB
    std::fs::write(&src, &payload).unwrap();

    // Bob accepts.
    let bob = b.clone();
    let mut ev = b.subscribe();
    let acc = tokio::spawn(async move {
        let mut got = None;
        while let Ok(e) = ev.recv().await {
            match e {
                LsEvent::Incoming {
                    session,
                    from,
                    files,
                } => {
                    assert_eq!(from, "alice");
                    assert_eq!(files[0].name, "hello.txt");
                    bob.decide(&session, true).unwrap();
                }
                LsEvent::Received { path, size, .. } => {
                    got = Some((path, size));
                    break;
                }
                _ => {}
            }
        }
        got.unwrap()
    });
    a.send(&peer, std::slice::from_ref(&src)).await.unwrap();
    let (path, size) = tokio::time::timeout(Duration::from_secs(10), acc)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(size as usize, payload.len());
    assert_eq!(std::fs::read_to_string(path).unwrap(), payload);

    // Bob declines.
    let bob = b.clone();
    let mut ev = b.subscribe();
    tokio::spawn(async move {
        while let Ok(e) = ev.recv().await {
            if let LsEvent::Incoming { session, .. } = e {
                bob.decide(&session, false).unwrap();
                break;
            }
        }
    });
    let err = a.send(&peer, &[src]).await.unwrap_err();
    assert!(err.to_string().contains("declined"), "{err}");
}

/// Nobody can offer files unless the user made the device visible, and that ends by itself.
#[tokio::test(flavor = "multi_thread")]
async fn hidden_unless_asked_for() {
    let tmp = std::env::temp_dir().join(format!("zc-ls-h-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp); // left over from a process with the same number
    let a = node(&tmp, "alice").await;
    let b = node(&tmp, "bob").await;
    let peer = a.peer_at("127.0.0.1".parse().unwrap(), b.port(), true);
    let src = tmp.join("x.txt");
    std::fs::write(&src, "x").unwrap();

    let mut ev = b.subscribe();
    assert!(b.visible_for().is_none());
    assert!(a.send(&peer, std::slice::from_ref(&src)).await.is_err());
    assert!(ev.try_recv().is_err(), "a hidden device was asked");

    b.show_for(Duration::from_millis(1500));
    assert!(b.visible_for().is_some());
    let bob = b.clone();
    let says_yes = tokio::spawn(async move {
        let Ok(LsEvent::Incoming { session, .. }) = ev.recv().await else {
            panic!()
        };
        bob.decide(&session, true).unwrap();
        ev
    });
    a.send(&peer, std::slice::from_ref(&src)).await.unwrap();
    says_yes.await.unwrap();

    tokio::time::sleep(Duration::from_millis(1600)).await;
    assert!(b.visible_for().is_none());
    let mut ev = b.subscribe();
    assert!(a.send(&peer, &[src]).await.is_err());
    assert!(ev.try_recv().is_err());
}

/// Needs working multicast on this machine, so it is not part of the normal run.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn discovery_by_multicast() {
    let tmp = std::env::temp_dir().join(format!("zc-ls-d-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp); // left over from a process with the same number
    let mk = |name: &str| Config {
        data_dir: tmp.join(name).join("data"),
        receive_dir: tmp.join(name).join("in"),
        alias: name.into(),
        model: "test".into(),
        device_type: "desktop".into(),
        port: 0,
        discovery: true,
    };
    let a = LocalSend::start(mk("alice")).await.unwrap();
    let b = LocalSend::start(mk("bob")).await.unwrap();
    // Alice wants to send, Bob to receive.
    b.show_for(Duration::from_secs(60));
    a.look_around();
    for _ in 0..20 {
        if a.peers().iter().any(|p| p.alias == "bob") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("not found: {:?} / {:?}", a.peers(), b.peers());
}

/// The ports exist only while something needs them.
#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_device_does_not_listen() {
    let tmp = fresh("closed");
    let b = node(&tmp, "bob").await;
    let port = b.port();
    let reachable = || std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
    assert!(!reachable(), "open before anyone asked");
    b.show_for(Duration::from_secs(60));
    assert!(reachable());
    b.stop().await;
    assert!(!reachable(), "open after hiding");
    b.show_for(Duration::from_millis(500));
    assert_eq!(b.port(), port);
    assert!(reachable());
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!reachable(), "open after the time ran out");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_keep_their_neighbours_and_a_message_waits_for_yes() {
    let tmp = fresh("msg");
    let a = node(&tmp, "alice").await;
    let b = node(&tmp, "bob").await;
    b.set_messages(true);
    b.show_for(Duration::from_secs(60));
    let peer = a.peer_at("127.0.0.1".parse().unwrap(), b.port(), true);
    std::fs::write(tmp.join("bob/in/IMG.jpg"), "mine").unwrap();
    std::fs::write(tmp.join("IMG.jpg"), "theirs").unwrap();

    let mut ev = b.subscribe();
    let bob = b.clone();
    let answers = tokio::spawn(async move {
        let mut got = Vec::new();
        while got.len() < 2 {
            match ev.recv().await.unwrap() {
                LsEvent::Incoming { session, .. } => {
                    let asked = bob.pending().unwrap();
                    assert!(!format!("{asked:?}").contains("secret"));
                    if asked.message {
                        assert_eq!(
                            bob.message_preview(&session).as_deref(),
                            Some("secret words")
                        );
                        assert!(bob.message_preview("another session").is_none());
                    }
                    bob.decide(&session, true).unwrap();
                }
                LsEvent::Received { name, .. } => got.push(name),
                LsEvent::Message { text, .. } => got.push(text),
                _ => {}
            }
        }
        got
    });
    a.send(&peer, &[tmp.join("IMG.jpg")]).await.unwrap();
    a.send_text(&peer, "secret words").await.unwrap();
    assert_eq!(answers.await.unwrap(), ["IMG (1).jpg", "secret words"]);
    assert_eq!(
        std::fs::read_to_string(tmp.join("bob/in/IMG.jpg")).unwrap(),
        "mine"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_stranger_is_told_why_and_giving_up_is_reported() {
    let tmp = fresh("busy");
    let a = node(&tmp, "alice").await;
    let b = node(&tmp, "bob").await;
    b.show_for(Duration::from_secs(60));
    let peer = a.peer_at("127.0.0.1".parse().unwrap(), b.port(), true);
    std::fs::write(tmp.join("x.txt"), "x").unwrap();
    let mut ev = b.subscribe();
    let (alice, to, file) = (a.clone(), peer.clone(), tmp.join("x.txt"));
    let first = tokio::spawn(async move { alice.send(&to, &[file]).await });
    assert!(matches!(ev.recv().await.unwrap(), LsEvent::Incoming { .. }));
    let e = a.send(&peer, &[tmp.join("x.txt")]).await.unwrap_err();
    assert_eq!(
        e.downcast_ref::<SendError>().unwrap().reason,
        SendFailure::Busy
    );
    first.abort();
    let next = tokio::time::timeout(Duration::from_secs(10), ev.recv()).await;
    assert!(matches!(next.unwrap().unwrap(), LsEvent::Missed { from, .. } if from == "alice"));
    assert!(b.pending().is_none());
}

/// A TLS connection to speak HTTP by hand, as badly as a stranger likes.
async fn raw(port: u16) -> tokio_rustls::client::TlsStream<TcpStream> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Anyone))
        .with_no_client_auth();
    let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    tokio_rustls::TlsConnector::from(Arc::new(tls))
        .connect("localhost".try_into().unwrap(), tcp)
        .await
        .unwrap()
}

#[derive(Debug)]
struct Anyone;

impl ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

async fn exchange(port: u16, request: &[u8]) -> String {
    let mut s = raw(port).await;
    let _ = s.write_all(request).await;
    let mut answer = vec![0u8; 512];
    let n = tokio::time::timeout(Duration::from_secs(15), s.read(&mut answer))
        .await
        .expect("hangs")
        .unwrap_or(0);
    String::from_utf8_lossy(&answer[..n]).into_owned()
}

fn prepare(body: &str) -> Vec<u8> {
    format!(
        "POST /api/localsend/v2/prepare-upload HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[tokio::test(flavor = "multi_thread")]
async fn oversized_requests_and_silent_callers_are_cut_off() {
    let tmp = fresh("limit");
    let b = node(&tmp, "bob").await;
    b.show_for(Duration::from_secs(60));

    let head = "POST /api/localsend/v2/prepare-upload HTTP/1.1\r\nhost: x\r\ntransfer-encoding: chunked\r\n\r\n";
    let mut request = head.as_bytes().to_vec();
    // Just over the limit and no final chunk: the answer must not wait for the rest.
    for _ in 0..20 {
        request.extend(format!("{:x}\r\n", 65536).into_bytes());
        request.extend(vec![b'a'; 65536]);
        request.extend(b"\r\n");
    }
    assert!(exchange(b.port(), &request)
        .await
        .starts_with("HTTP/1.1 413"));

    let many: Vec<String> = (0..1001)
        .map(|i| format!("\"{i}\":{{\"fileName\":\"a\",\"size\":1}}"))
        .collect();
    let body = format!(
        "{{\"info\":{{\"alias\":\"x\"}},\"files\":{{{}}}}}",
        many.join(",")
    );
    assert!(exchange(b.port(), &prepare(&body))
        .await
        .starts_with("HTTP/1.1 400"));

    let mut ev = b.subscribe();
    let body = r#"{"info":{"alias":"x"},"files":{"1":{"fileName":"a","size":900000000000000000}}}"#;
    assert!(exchange(b.port(), &prepare(body))
        .await
        .starts_with("HTTP/1.1 500"));
    assert!(matches!(ev.recv().await.unwrap(), LsEvent::NoSpace { .. }));

    let mut s = raw(b.port()).await;
    s.write_all(b"POST /api/localsend/v2/register HTTP/1.1\r\n")
        .await
        .unwrap();
    let mut answer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(15), s.read_to_end(&mut answer))
        .await
        .expect("still open after 15 s");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_or_stopped_transfer_leaves_nothing() {
    let tmp = fresh("half");
    let b = node(&tmp, "bob").await;
    b.show_for(Duration::from_secs(60));
    let dir = tmp.join("bob/in");
    let files = || -> Vec<String> {
        std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    let wait_for = |n: usize| {
        let files = &files;
        async move {
            for _ in 0..100 {
                if files().len() == n {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("files: {:?}", files());
        }
    };

    let mut ev = b.subscribe();
    let mut s = raw(b.port()).await;
    let body = r#"{"info":{"alias":"x"},"files":{"f":{"fileName":"half.bin","size":1000}}}"#;
    s.write_all(&prepare(body)).await.unwrap();
    let Ok(LsEvent::Incoming { session, .. }) = ev.recv().await else {
        panic!()
    };
    b.decide(&session, true).unwrap();
    let mut answer = vec![0u8; 1024];
    let n = s.read(&mut answer).await.unwrap();
    let text = String::from_utf8_lossy(&answer[..n]).into_owned();
    let v: serde_json::Value = serde_json::from_str(&text[text.find('{').unwrap()..]).unwrap();
    let upload = format!(
        "POST /api/localsend/v2/upload?sessionId={session}&fileId=f&token={} HTTP/1.1\r\nhost: x\r\ncontent-length: 1000\r\n\r\nabc",
        v["files"]["f"].as_str().unwrap()
    );

    s.write_all(upload.as_bytes()).await.unwrap();
    wait_for(1).await;
    assert!(files()[0].ends_with(".part"), "not under its name yet");
    drop(s);
    wait_for(0).await;

    // Turned off in the middle.
    let mut again = raw(b.port()).await;
    again.write_all(upload.as_bytes()).await.unwrap();
    wait_for(1).await;
    b.stop().await;
    assert!(files().is_empty(), "{:?}", files());
}
