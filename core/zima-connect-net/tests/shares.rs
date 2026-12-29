mod raw;
use raw::*;
use std::time::Duration;
use zima_connect_net::{Code, Event, Node, Refused, Share};

#[tokio::test(flavor = "multi_thread")]
async fn files_wait_for_consent_and_text_can_be_declined() {
    let dir = tmp("consent");
    let a = Node::start_interactive(cfg(&dir, "sender")).await.unwrap();
    let b = Node::start_interactive(cfg(&dir, "receiver"))
        .await
        .unwrap();
    let peer = a.pair(&b.pairing_ticket().await.unwrap()).await.unwrap();
    let mut rx = b.subscribe();
    let path = dir.join("sample.png");
    image::RgbImage::new(4, 4).save(&path).unwrap();
    let download = dir.join("receiver/dl/sample.png");
    for accept in [false, true] {
        let send = a.send_file(&peer.id, &path);
        let decide = async {
            while let Ok(event) = rx.recv().await {
                if let Event::ShareRequest {
                    req_id,
                    share: Share::File { preview, .. },
                    ..
                } = event
                {
                    assert!(!download.exists());
                    assert!(preview.unwrap().starts_with("iVBOR"));
                    b.answer_share(req_id, accept).unwrap();
                    assert!(b.answer_share(req_id, true).is_err());
                    return;
                }
            }
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(20), async {
            tokio::join!(send, decide)
        })
        .await
        .unwrap();
        assert_eq!(result.is_ok(), accept, "{result:?}");
        assert_eq!(download.exists(), accept);
    }
    assert_eq!(
        std::fs::read(path).unwrap(),
        std::fs::read(download).unwrap()
    );
    let mut tx = a.subscribe();
    let cancel = async {
        let id = loop {
            if let Event::Transfer {
                id, waiting: true, ..
            } = tx.recv().await.unwrap()
            {
                break id;
            }
        };
        let request = loop {
            if let Event::ShareRequest { req_id, .. } = rx.recv().await.unwrap() {
                break req_id;
            }
        };
        assert!(a.cancel_transfer(id));
        while let Ok(event) = rx.recv().await {
            if matches!(event, Event::ShareClosed{req_id} if req_id==request) {
                break;
            }
        }
        assert!(b.answer_share(request, true).is_err());
    };
    let other = dir.join("cancel.bin");
    std::fs::write(&other, b"cancel").unwrap();
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(a.send_file(&peer.id, &other), cancel)
    })
    .await
    .unwrap();
    assert!(result.is_err());
    assert!(!dir.join("receiver/dl/cancel.bin").exists());
    let decline = async {
        while let Ok(event) = rx.recv().await {
            if let Event::ShareRequest {
                req_id,
                share: Share::Text { value },
                ..
            } = event
            {
                assert_eq!(value, "abc");
                b.answer_share(req_id, false).unwrap();
                return;
            }
        }
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(a.send_clipboard(&peer.id, "abc".into()), decline)
    })
    .await
    .unwrap();
    assert_eq!(
        result.unwrap_err().downcast::<Refused>().unwrap().code,
        Code::NotAllowed
    );
}
