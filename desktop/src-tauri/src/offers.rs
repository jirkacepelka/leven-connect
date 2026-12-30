//! Share decisions are keyed by the node's one-shot request ID.
use crate::state::{AppState, SharedState};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};
use tauri_plugin_clipboard_manager::ClipboardExt;
use zima_connect_net::Share;

#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    pub id: u64,
    pub from_name: String,
    #[serde(flatten)]
    pub share: Share,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Handling {
    /// The user does not want these at all.
    Ignore,
    /// Notification with a button.
    Ask,
    Automatic,
}

pub fn handling(receive: bool, automatic: bool, own_device: bool) -> Handling {
    match (receive, automatic && own_device) {
        (false, _) => Handling::Ignore,
        (true, false) => Handling::Ask,
        (true, true) => Handling::Automatic,
    }
}

#[derive(Default)]
pub struct Offers(Mutex<Vec<Offer>>);
impl Offers {
    pub fn take(&self, id: u64) -> Option<Offer> {
        let mut g = self.0.lock().unwrap();
        let i = g.iter().position(|o| o.id == id)?;
        Some(g.remove(i))
    }

    pub fn all(&self) -> Vec<Offer> {
        self.0.lock().unwrap().clone()
    }
}

pub fn arrived(app: &AppHandle, state: &SharedState, id: u64, from: &str, from_name: String, share: Share) {
    let own = state.node.contacts().iter().any(|c| c.id == from && c.mine);
    let how = if from.starts_with("guest-") {
        Handling::Ask
    } else {
        let s = state.settings.lock().unwrap();
        match &share {
            Share::File { .. } => handling(true, s.trusted_files.iter().any(|d| d == from), true),
            Share::Text { .. } => handling(s.clipboard_in, s.clipboard_auto, own),
            Share::Link { .. } => handling(s.links_in, s.links_auto, own),
        }
    };
    let offer = Offer { id, from_name, share };
    match how {
        Handling::Ignore => {
            let _ = state.node.answer_share(id, false);
        }
        Handling::Automatic => {
            if state.node.answer_share(id, true).is_ok() {
                if let Err(e) = perform(app, state, offer, true) {
                    state.log("problem", "Could not use shared item", e, false, None);
                }
            }
        }
        Handling::Ask => {
            let title = format!("Share from {}", offer.from_name);
            state.offers.0.lock().unwrap().push(offer);
            let _ = app.emit("offers", ());
            let a = app.clone();
            notify(app, &title, "Open Leven Connect to review the request", "Review", move |_| {
                crate::show_main(&a)
            });
        }
    }
}

pub fn accept(app: &AppHandle, state: &AppState, id: u64) -> Result<(), String> {
    let offer = state.offers.take(id).ok_or("Request expired")?;
    state.node.answer_share(id, true).map_err(|e| e.to_string())?;
    perform(app, state, offer, false)
}

fn perform(app: &AppHandle, state: &AppState, o: Offer, automatic: bool) -> Result<(), String> {
    let link = matches!(o.share, Share::Link { .. });
    let value = match o.share {
        Share::File { .. } => return Ok(()),
        Share::Link { value } | Share::Text { value } => value,
    };
    let title = if link && automatic {
        open::that(&value).map_err(|e| e.to_string())?;
        "Link opened"
    } else {
        app.clipboard().write_text(&value).map_err(|e| e.to_string())?;
        if link {
            "Link copied"
        } else {
            "Text copied"
        }
    };
    state.log_text(
        if link { "link" } else { "clipboard" },
        title,
        format!("from {}", o.from_name),
        value,
    );
    Ok(())
}

/// A system notification with a button. `on(true)`: the button, `on(false)`: the notification itself.
/// The notification plugin has no buttons on computers, so this uses the libraries below it.
#[cfg(windows)]
pub fn notify(app: &AppHandle, title: &str, body: &str, button: &str, on: impl Fn(bool) + Send + 'static) {
    use tauri_winrt_notification::Toast;
    // Windows only shows notifications of installed apps; a build started by hand borrows an id.
    let built = std::env::current_exe().is_ok_and(|p| {
        p.parent()
            .is_some_and(|d| d.ends_with("target/debug") || d.ends_with("target/release"))
    });
    let id = if built {
        Toast::POWERSHELL_APP_ID.to_string()
    } else {
        crate::windows_share::app_id().unwrap_or_else(|| app.config().identifier.clone())
    };
    let r = Toast::new(&id)
        .title(title)
        .text1(body)
        .add_button(button, "use")
        .on_activated(move |action| {
            on(action.as_deref() == Some("use"));
            Ok(())
        })
        .show();
    if let Err(e) = r {
        eprintln!("no notification: {e}");
    }
}

#[cfg(target_os = "linux")]
pub fn notify(_app: &AppHandle, title: &str, body: &str, button: &str, on: impl Fn(bool) + Send + 'static) {
    let mut n = notify_rust::Notification::new();
    // Some notification areas read the body as markup.
    let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    n.appname("Leven Connect")
        .summary(title)
        .body(&body)
        .action("default", "Show")
        .action("use", button);
    // Waits until the notification is used or closed.
    std::thread::spawn(move || match n.show() {
        Ok(h) => h.wait_for_action(|a| match a {
            "use" => on(true),
            "default" => on(false),
            _ => {}
        }),
        Err(e) => eprintln!("no notification: {e}"),
    });
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn notify(app: &AppHandle, title: &str, body: &str, _button: &str, _on: impl Fn(bool) + Send + 'static) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn nothing_happens_by_itself_unless_turned_on_for_own_devices() {
        let s = Settings::default();
        assert!(!s.links_auto && !s.clipboard_auto);
        assert_eq!(handling(s.links_in, s.links_auto, true), Handling::Ask);
        assert_eq!(handling(true, true, true), Handling::Automatic);
        assert_eq!(handling(true, true, false), Handling::Ask);
        assert_eq!(handling(false, true, true), Handling::Ignore);
    }

    /// Settings saved by an older version do not turn it on either.
    #[test]
    fn older_settings_do_not_turn_it_on() {
        let s: Settings = serde_json::from_str("{\"links_in\":true,\"clipboard_in\":true}").unwrap();
        assert!(!s.links_auto && !s.clipboard_auto);
    }

    #[test]
    fn one_decision_per_share() {
        let offers = Offers::default();
        offers.0.lock().unwrap().push(Offer {
            id: 12,
            from_name: "A".into(),
            share: Share::Text { value: "x".into() },
        });
        assert!(offers.take(12).is_some());
        assert!(offers.take(12).is_none());
    }
}
