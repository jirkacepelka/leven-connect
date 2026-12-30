//! Windows Explorer appends paths to our shortcut. Never run or send a file here.
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Mutex;

static PENDING: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn draft(args: impl IntoIterator<Item = String>) -> Option<Value> {
    let mut args = args.into_iter();
    args.next()?; // executable
    if args.next()? != "--send-to" {
        return None;
    }
    let mut paths = Vec::new();
    for arg in args {
        let path = Path::new(&arg);
        if !path.is_absolute() || !path.is_file() {
            return Some(json!({"error": "Select files that are available on this computer. Folders cannot be sent."}));
        }
        if !paths.contains(&arg) {
            paths.push(arg);
        }
    }
    if paths.is_empty() {
        return Some(json!({"error": "Select a file in Explorer and choose Send to → Leven Connect."}));
    }
    Some(json!({"paths": paths}))
}

pub fn enqueue(args: impl IntoIterator<Item = String>) {
    if let Some(item) = draft(args) {
        PENDING.lock().unwrap().push(item);
    }
}

pub fn take() -> Vec<Value> {
    std::mem::take(&mut *PENDING.lock().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_send_to_stages_files() {
        let exe = std::env::current_exe().unwrap().to_string_lossy().to_string();
        assert_eq!(draft(["app".into(), exe.clone()]), None);
        assert_eq!(draft(["app".into(), "--minimized".into()]), None);
        let args = ["app".into(), "--send-to".into(), exe.clone(), exe.clone()];
        assert_eq!(draft(args), Some(json!({"paths":[exe]})));
        assert!(draft(["app".into(), "--send-to".into(), "relative".into()]).unwrap()["error"].is_string());
    }

    #[test]
    fn paths_with_spaces_and_commas_stay_intact() {
        let file = std::env::temp_dir().join(format!("Leven č, test {}.bat", std::process::id()));
        std::fs::File::create_new(&file).unwrap();
        let name = file.to_string_lossy().to_string();
        enqueue(["app".into(), "--send-to".into(), name.clone()]);
        std::fs::remove_file(file).unwrap();
        assert_eq!(take(), vec![json!({"paths":[name]})]);
        assert!(take().is_empty());
    }
}
