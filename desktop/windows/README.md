# Windows sharing

## Explorer Send to

Install either the EXE or MSI and start Leven Connect. Select one or more local files in Explorer.
On Windows 11 choose **Show more options → Send to → Leven Connect**. The app opens a draft for
review, including when it is already running in the tray. Check the recipient and confirm the send.
This shortcut is installed for the installing user and removed on uninstall.

## Windows 11 Share panel

The Windows 11 preview runs the Tauri app as a packaged desktop application.
The manifest registers files, text and web links with [Windows Share](https://learn.microsoft.com/en-us/windows/apps/develop/windows-integration/integrate-sharesheet-receive).
The standalone installer does not register a Share target. Use one installation at a time.

## Build and test locally

Use an x64 Windows 11 machine with the Windows SDK, Rust MSVC, WebView2 and Node.js.
In PowerShell from the desktop directory run the following commands.

```powershell
npm ci
npx tauri build --no-bundle
.\windows\package.ps1 -Version 0.7.0.1
```

The script uses MakeAppx with validation enabled. For internal testing on Windows 11 it produces
an [unsigned MSIX](https://learn.microsoft.com/windows/msix/package/unsigned-package) with a dedicated
preview identity. Review the build and close any running copy before installing. The following
command needs an elevated PowerShell session because the package contains executable code.

```powershell
Add-AppxPackage -Path ".\src-tauri\target\release\LevenConnect-0.7.0.1-x64.msix" -AllowUnsigned
```

For distribution, assign the release identity and certificate subject, remove the unsigned
publisher OID and sign with the publisher's trusted code signing certificate. A new package
identity may have separate Windows app storage. Upgrade the MSIX with a higher package version.
The standalone updater stays off for packaged installs.

The **windows-share-preview** workflow artifact contains the MSIX and an optional shortcut helper.
For both Explorer menus with the preview, install the MSIX first, then run
**SendTo-Preview.ps1** from the extracted artifact in a normal PowerShell session.
The helper uses the package execution alias. Run it with **-Remove** before removing the preview.
Do not install both the packaged and standalone applications together.

## Activation checks

1. Start the app, pair a device, then quit from the tray.
2. Select a local file in Explorer and choose **Share → Leven Connect**. The Send window should
   show only that file. Pick the recipient and confirm that the peer gets the request.
3. Repeat with the app running in the tray. Check that the existing window opens.
4. Share a URL and plain text from a compatible app. Cancel once and check that no content is sent.
5. Share several files at once. Check that all of them appear in the draft. A folder should report an error.

Windows hands the app a draft. The receiving instance reads it from package temporary storage
and deletes it. A draft left behind after a crash is discarded after ten minutes on the next launch.
The app does not transmit anything until the user picks a recipient.
