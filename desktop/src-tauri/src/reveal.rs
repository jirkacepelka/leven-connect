//! Select a file using the native shell. Never parse a user-supplied path as arguments.
use std::path::Path;

pub fn show(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || !path.is_file() {
        return Err("File moved or deleted. Check its original location.".into());
    }
    platform(path).map_err(|e| format!("Could not show the file in its folder: {e}"))
}

#[cfg(windows)]
fn platform(path: &Path) -> anyhow::Result<()> {
    use windows::{
        core::HSTRING,
        Win32::{
            System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
            UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName},
        },
    };
    let path = HSTRING::from(path.as_os_str());
    // Own the COM apartment, regardless of which thread Tauri dispatches the command on.
    std::thread::spawn(move || -> windows::core::Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let mut item = std::ptr::null_mut();
            let result = SHParseDisplayName(&path, None, &mut item, 0, None)
                // A zero child count selects the item described by the absolute ID list.
                .and_then(|_| SHOpenFolderAndSelectItems(item, None, 0));
            CoTaskMemFree(Some(item.cast()));
            CoUninitialize();
            result
        }
    })
    .join()
    .map_err(|_| anyhow::anyhow!("Windows Explorer did not respond"))??;
    Ok(())
}

#[cfg(not(windows))]
fn platform(path: &Path) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg("-R").arg(path).status()?;
    #[cfg(not(target_os = "macos"))]
    let status = std::process::Command::new("xdg-open")
        .arg(path.parent().ok_or_else(|| anyhow::anyhow!("Missing parent folder"))?)
        .status()?;
    anyhow::ensure!(status.success(), "File manager could not open this location");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_files_and_directories_never_launch_explorer() {
        let root = std::env::temp_dir();
        assert!(show(&root).is_err());
        assert!(show(&root.join("missing Leven item, 01.txt")).is_err());
        assert!(show(Path::new("relative.txt")).is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "opens Explorer for a test file selected by the tester"]
    fn selects_in_explorer() {
        show(Path::new(&std::env::var_os("LEVEN_TEST_FILE").unwrap())).unwrap();
    }
}
