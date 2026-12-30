use super::*;
use tokio::{io::AsyncReadExt, net::TcpStream, time::timeout};

async fn setup() -> Node {
    let dir = std::env::temp_dir().join(format!("guest-test-{}", rand::random::<u64>()));
    Node::start_interactive(crate::NodeConfig {
        data_dir: dir.clone(),
        download_dir: dir.join("files"),
        device_name: "Guest test".into(),
        platform: "linux".into(),
        internet: false,
        hub: None,
    })
    .await
    .unwrap()
}

async fn send(url: &str, endpoint: &str, name: &str) -> String {
    let (host, key) = url
        .strip_prefix("http://")
        .unwrap()
        .split_once("/#")
        .unwrap();
    let mut conn = TcpStream::connect(host).await.unwrap();
    let file = B64.encode(name);
    let request=format!("POST /{endpoint} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {key}\r\nX-File-Name: {file}\r\nContent-Length: 4\r\n\r\ntest");
    conn.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    timeout(Duration::from_secs(5), conn.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    response
}

#[tokio::test]
async fn guest_approval_and_revocation() {
    let node = setup().await;
    assert!(node.start_guest(0).await.is_err());
    let url = node
        .listen_guest(Ipv4Addr::LOCALHOST, Duration::from_secs(20))
        .await
        .unwrap()
        .url;
    let host = url[7..].split('/').next().unwrap();
    let dir = &node.inner.cfg.download_dir;
    let mut rx = node.subscribe();
    assert!(send(&format!("{url}x"), "text", "")
        .await
        .contains("403 Forbidden"));
    assert!(send(&url, "file", "../unsafe")
        .await
        .contains("400 Bad Request"));
    for (endpoint, accept) in [
        ("text", true),
        ("file", false),
        ("file", true),
        ("file", true),
    ] {
        let link = url.clone();
        let sending = tokio::spawn(async move { send(&link, endpoint, "Léto.txt").await });
        loop {
            let event = timeout(Duration::from_secs(5), rx.recv())
                .await
                .unwrap()
                .unwrap();
            if let Event::ShareRequest {
                req_id,
                from,
                share,
                ..
            } = event
            {
                assert!(from.starts_with("guest-"));
                if endpoint == "text" {
                    assert!(matches!(share,Share::Text{value} if value=="test"));
                }
                node.answer_share(req_id, accept).unwrap();
                break;
            }
        }
        let response = sending.await.unwrap();
        assert!(
            response.starts_with(if accept {
                "HTTP/1.1 201"
            } else {
                "HTTP/1.1 409"
            }),
            "{response}"
        );
        if !accept {
            assert!(!dir.join("Léto.txt").exists());
        }
    }
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 2);
    assert_eq!(std::fs::read(dir.join("Léto.txt")).unwrap(), b"test");
    node.stop_guest().await;
    assert!(node.guest_status().await.is_none());
    assert!(TcpStream::connect(host).await.is_err());
    std::fs::remove_dir_all(&node.inner.cfg.data_dir).unwrap();
}

#[tokio::test]
async fn expiry_cancels_pending_offer() {
    let node = setup().await;
    let mut rx = node.subscribe();
    let link = node
        .listen_guest(Ipv4Addr::LOCALHOST, Duration::from_secs(1))
        .await
        .unwrap();
    let sending = tokio::spawn(async move { send(&link.url, "text", "").await });
    let mut pending = None;
    timeout(Duration::from_secs(5), async {
        loop {
            match rx.recv().await.unwrap() {
                Event::ShareRequest { req_id, .. } => pending = Some(req_id),
                Event::ShareClosed { req_id } if pending == Some(req_id) => break,
                _ => (),
            }
        }
    })
    .await
    .unwrap();
    assert!(node.guest_status().await.is_none());
    assert!(node.answer_share(pending.unwrap(), true).is_err());
    let _ = sending.await;
    std::fs::remove_dir_all(&node.inner.cfg.data_dir).unwrap();
}

#[test]
fn sleep_and_clock_changes_cannot_extend_access() {
    let extra = Duration::from_secs(60);
    assert!(Deadline {
        monotonic: Instant::now() + extra,
        wall: SystemTime::now()
    }
    .remaining()
    .is_zero());
    assert!(Deadline {
        monotonic: Instant::now(),
        wall: SystemTime::now() + extra
    }
    .remaining()
    .is_zero());
}
