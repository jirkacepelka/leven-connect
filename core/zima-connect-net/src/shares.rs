//! Consent and progress for interactive clients. Library users opt in at startup.
use super::*;
use std::sync::atomic::Ordering;
use tokio::sync::oneshot;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Share {
    Text {
        value: String,
    },
    Link {
        value: String,
    },
    File {
        name: String,
        size: u64,
        preview: Option<String>,
    },
}

// Only send a small RGB raster. Never forward a sender-supplied image container to a WebView.
pub(super) fn thumbnail(path: &Path) -> Option<String> {
    use image::{ImageFormat, ImageReader};
    if path.metadata().ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let rgb = reader.decode().ok()?.thumbnail(160, 120).to_rgb8();
    let mut data = vec![rgb.width() as u8, rgb.height() as u8];
    data.extend_from_slice(rgb.as_raw());
    Some(base64::engine::general_purpose::STANDARD.encode(data))
}

pub(super) fn safe_preview(raw: &str) -> Option<String> {
    if raw.len() > 77000 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(raw).ok()?;
    let (&w, rest) = bytes.split_first()?;
    let (&h, pixels) = rest.split_first()?;
    if !(1..=160).contains(&w)
        || !(1..=120).contains(&h)
        || pixels.len() != w as usize * h as usize * 3
    {
        return None;
    }
    let img = image::RgbImage::from_raw(w.into(), h.into(), pixels.to_vec())?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(out.into_inner()))
}

impl Node {
    pub fn answer_share(&self, req_id: u64, accept: bool) -> Result<()> {
        self.inner
            .decisions
            .lock()
            .unwrap()
            .remove(&req_id)
            .filter(|tx| !tx.is_closed())
            .ok_or_else(|| anyhow!("Request expired"))?
            .send(accept)
            .map_err(|_| anyhow!("Request expired"))
    }

    pub(super) async fn consent(
        &self,
        from: &str,
        from_name: &str,
        share: Share,
    ) -> Result<(), Refused> {
        if !self.inner.interactive {
            return Ok(());
        }
        let req_id = self.inner.next_call.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.inner.decisions.lock().unwrap();
            if pending.len() >= 10 {
                return Err(Refused::new(Code::Full, "Too many pending requests"));
            }
            pending.insert(req_id, tx);
        }
        let _guard = Pending(self, req_id);
        let request = Event::ShareRequest {
            req_id,
            from: from.into(),
            from_name: from_name.into(),
            share,
        };
        if self.inner.events.send(request).is_err() {
            return Err(Refused::new(Code::NoAnswer, "Receiver unavailable"));
        }
        match tokio::time::timeout(Duration::from_secs(120), rx).await {
            Ok(Ok(true)) => Ok(()),
            Ok(Ok(false)) => Err(Refused::new(Code::NotAllowed, "Request declined")),
            _ => Err(Refused::new(Code::NoAnswer, "Request expired")),
        }
    }

    pub fn cancel_transfer(&self, id: u64) -> bool {
        self.inner
            .transfers
            .lock()
            .unwrap()
            .remove(&id)
            .is_some_and(|tx| tx.send(()).is_ok())
    }
}

struct Pending<'a>(&'a Node, u64);
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.0.inner.decisions.lock().unwrap().remove(&self.1);
        let _ = self
            .0
            .inner
            .events
            .send(Event::ShareClosed { req_id: self.1 });
    }
}

#[derive(Clone)]
pub(super) struct Progress {
    node: Node,
    id: u64,
    name: String,
    size: u64,
    outgoing: bool,
    last: Arc<Mutex<Option<Instant>>>,
}

pub(super) struct Transfer(pub Progress, pub oneshot::Receiver<()>);

impl Transfer {
    pub fn new(node: &Node, name: &str, size: u64, outgoing: bool) -> Self {
        let id = node.inner.next_call.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        node.inner.transfers.lock().unwrap().insert(id, tx);
        let p = Progress {
            node: node.clone(),
            id,
            name: name.into(),
            size,
            outgoing,
            last: Default::default(),
        };
        p.emit(0, outgoing, false);
        Self(p, rx)
    }
}
impl Progress {
    pub fn update(&self, bytes: u64) {
        if !self.node.inner.interactive {
            return;
        }
        let mut last = self.last.lock().unwrap();
        if bytes != self.size && last.is_some_and(|t| t.elapsed() < Duration::from_millis(180)) {
            return;
        }
        *last = Some(Instant::now());
        self.emit(bytes, false, false);
    }
    fn emit(&self, bytes: u64, waiting: bool, finished: bool) {
        if self.node.inner.interactive {
            let _ = self.node.inner.events.send(Event::Transfer {
                id: self.id,
                name: self.name.clone(),
                size: self.size,
                outgoing: self.outgoing,
                bytes,
                waiting,
                finished,
            });
        }
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.0
            .node
            .inner
            .transfers
            .lock()
            .unwrap()
            .remove(&self.0.id);
        self.0.emit(0, false, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_bounded_rgb_is_rendered() {
        for raw in [
            vec![],
            vec![0, 0],
            vec![160, 120, 0],
            vec![1, 1, 1, 2, 3, 4],
        ] {
            assert!(safe_preview(&base64::engine::general_purpose::STANDARD.encode(raw)).is_none());
        }
        assert!(safe_preview("AQEBAgM=").unwrap().starts_with("iVBOR"));
    }
}
