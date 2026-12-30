//! Windows Share activation is per process. Read it before the single-instance plugin exits
//! the second process. The tray instance consumes and immediately removes each staged draft.
use std::{fs, path::PathBuf};
use windows::{
    core::{Interface, HSTRING},
    ApplicationModel::{
        Activation::IShareTargetActivatedEventArgs,
        AppInstance,
        DataTransfer::{DataPackageView, StandardDataFormats as Formats},
    },
    Storage::ApplicationData,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

pub fn app_id() -> Option<String> {
    windows::ApplicationModel::AppInfo::Current()
        .ok()?
        .AppUserModelId()
        .ok()
        .map(|id| id.to_string())
        .filter(|id| !id.is_empty())
}

fn directory() -> anyhow::Result<PathBuf> {
    let path = ApplicationData::Current()?.TemporaryFolder()?.Path()?;
    Ok(PathBuf::from(path.to_string()).join("LevenShare"))
}

fn stage(data: DataPackageView) -> anyhow::Result<()> {
    let draft = if data.Contains(&Formats::StorageItems()?)? {
        let items = data.GetStorageItemsAsync()?.join()?;
        let mut paths = Vec::new();
        for index in 0..items.Size()? {
            let path = items.GetAt(index)?.Path()?.to_string();
            anyhow::ensure!(std::path::Path::new(&path).is_file(), "Choose local files, not folders");
            paths.push(path);
        }
        anyhow::ensure!(!paths.is_empty(), "Choose at least one file");
        serde_json::json!({"paths": paths})
    } else {
        let text = if data.Contains(&Formats::WebLink()?)? {
            data.GetWebLinkAsync()?.join()?.AbsoluteUri()?.to_string()
        } else {
            data.GetTextAsync()?.join()?.to_string()
        };
        anyhow::ensure!(!text.is_empty() && text.len() <= 1024 * 1024, "Empty or oversized text");
        serde_json::json!({"value": text})
    };
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{:?}.json", windows::core::GUID::new()?));
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(&draft)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}

pub fn activate() {
    // Don't change the WebView's STA apartment.
    let _ = std::thread::spawn(|| {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        if let Ok(op) = AppInstance::GetActivatedEventArgs()
            .and_then(|a| a.cast::<IShareTargetActivatedEventArgs>())
            .and_then(|a| a.ShareOperation())
        {
            let _ = op.ReportStarted();
            match op.Data().map_err(anyhow::Error::from).and_then(stage) {
                Ok(()) => {
                    let _ = op.ReportDataRetrieved();
                    let _ = op.ReportCompleted();
                }
                Err(e) => {
                    let _ = op.ReportError(&HSTRING::from(e.to_string()));
                }
            }
        }
        unsafe { RoUninitialize() };
    })
    .join();
}

pub fn take() -> Vec<serde_json::Value> {
    std::thread::spawn(|| {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return vec![];
        }
        let mut drafts = Vec::new();
        if let Some(entries) = directory().ok().and_then(|p| fs::read_dir(p).ok()) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().is_none_or(|s| s != "json") {
                    continue;
                }
                let Ok(meta) = e.metadata() else { continue };
                if !meta.is_file() || meta.is_symlink() {
                    continue;
                }
                if meta.len() <= 8 * 1024 * 1024
                    && meta
                        .modified()
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age.as_secs() < 600)
                {
                    if let Ok(data) = fs::read(&p) {
                        if let Ok(draft) = serde_json::from_slice(&data) {
                            drafts.push(draft);
                        }
                    }
                }
                let _ = fs::remove_file(p);
            }
        }
        unsafe { RoUninitialize() };
        drafts
    })
    .join()
    .unwrap_or_default()
}
