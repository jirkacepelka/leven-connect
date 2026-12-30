# Leven Connect

Connects your computers and phones: files, clipboard, notifications, calls and texts, remote
control. At home and away, with your own server or without one.

It is also a toolkit: everything between devices, including LocalSend and Quick Share, is one Rust
library that distributions and other apps can build on. See
[Building on Leven Connect](docs/implementing.md).

## How it works

Paired devices talk **directly to each other**, encrypted end to end. There is no account and no port to
open. Each device has its own key; the path is found automatically: the home network first, a direct
connection over the internet when both sides allow it, otherwise a relay that passes on encrypted
data it cannot read.

The household server is **optional**. Two devices can be paired with a code and need nothing else.
The server adds:

- one list of people and devices, with rules for who may do what to whom,
- an encrypted offline queue (10 minutes by default for notifications, 48 hours for files and clipboard text),
- a personal shelf for files (**not** encrypted: whoever manages the server can read it),
- optionally your own relay, when the server has a public address.

## Receive without pairing

Choose **Receive via QR** on desktop or **Receive via guest link** on Android. Choose a duration
(5, 10, 30 or 60 minutes), then **Create link**. Share the link or let your guest scan the QR
with their camera. The guest uses a browser on the same private network. Keep the receiver running.
Choose **Hide** to leave the link open or **Stop link** to close it and cancel outstanding requests.

Each submission needs approval. **Accept** saves a file with a unique name. **Copy** copies text or
a link. Guests cannot browse files, read history or join your household. Each upload is limited to
one file up to 64 MiB or 16 KiB of text. Finish the upload before the countdown ends.

Guest links use unencrypted local HTTP. Only use them on a trusted network. For sensitive material,
use paired transfers. A VPN, client isolation or a firewall can prevent local access. A guest link
uses the current private IPv4 address. Create another link after changing networks.

Read about [planned managed hosting](docs/hosting.md). Direct pairing and self-hosting stay available.

## What it does

| | Windows, Linux | Android |
|---|---|---|
| Send files, texts, links | yes | yes |
| Copy received texts by itself | own devices, when turned on | own devices, when turned on |
| Receive while off (with a server) | yes | yes |
| Ring to find a device | yes | yes |
| Notifications of the phone | shows them | sends them |
| Calls and text messages of the phone | dial, answer, read, write | provides them |
| Screen of the phone | view and control, quality follows the line | provides it |
| Files of another device as a folder | yes | provides them |
| Touchpad, keyboard, media keys | is controlled | controls |
| LocalSend | send and receive | send and receive |
| Quick Share | send and receive | no |

LocalSend and Quick Share see a device only for ten minutes after you ask for it.

There is no app for macOS and iOS yet. What is ready for one and what these systems allow is in
[Building on Leven Connect](docs/implementing.md).

## Local Connect

On a paired computer or phone, review the sender and preview before choosing **Accept**, **Copy**
or **Decline**. Live requests expire after two minutes. Both updated apps wait for file approval
before transferring the original. JPEG and PNG photos can include a thumbnail. Other files show
their name and size. The sender sees whether a live transfer succeeded, was declined or expired.
Offline delivery is marked **Queued** and has no later read receipt.

Under **Settings → Trusted devices**, opt in to saving files automatically for individual devices.
This never opens a file. Nearby LocalSend and Quick Share devices still require confirmation.
Use **Appearance** to follow the system or choose a light or dark theme.

Use **Activity** to search and filter the current session, open a document, copy text or links,
or send an item again. On desktop, **Show** reveals a file in its folder. Executables, shortcuts
and unrecognized types are revealed instead of launched. Android opens files through the system
viewer and offers a Downloads shortcut. Content grants can expire when the source app closes.
History lives in memory (100 desktop items, 50 Android items). Clipboard contents can be sensitive.

Android accepts shared files, plain text and web links. For the Windows 11 Share menu, use
the [MSIX preview](desktop/windows/README.md). The EXE and MSI installers add **Send to → Leven Connect** in Explorer.
Select one or more files, then review the draft before sending.

The interface uses the [Leven design tokens](https://github.com/Leven-OS/design/tree/7b2c8cfafa2073d4004335dcad8aa033d20f7fc2)
and Sora (SIL OFL). Existing package IDs, storage keys and protocol identifiers are unchanged.
If an earlier version refuses the renamed repository’s download URL, install the update manually
from [Releases](https://github.com/jirkacepelka/leven-connect/releases).

## Parts

| Directory | What it is |
|---|---|
| `core/zima-connect-net` | everything between devices: connections, household, queue, LocalSend, Quick Share |
| `core/zima-connect-hub` | the household server and its dashboard |
| `core/zima-connect-android` | the bridge between `zima-connect-net` and the Android app |
| `desktop` | app for Windows and Linux (Tauri 2, Svelte) |
| `android` | app for Android (Kotlin, Jetpack Compose) |
| `server` | Docker image and ZimaOS app of the server |

What travels between devices is described in [docs/protocol.md](docs/protocol.md).

## Installing

Apps are in [Releases](https://github.com/jirkacepelka/leven-connect/releases).

### Server

```bash
cd server
docker compose up -d
docker logs zima-connect
```

Open `http://<server>:9121`. The first time it asks for the code from the log and for a new
password. The dashboard uses plain HTTP: open it only from a network you trust.

In **Server → Notifications** set the maximum time in minutes. Zero disables offline notification
storage. The dashboard persists the value in the data volume and applies shorter limits to waiting
items immediately. Before the first dashboard change, the server uses `ZC_NOTIFICATION_TTL_MINUTES`
(default 10). Files and clipboard items keep their separate two-day deadline. Rebuild the server
from this branch to use these controls before a new container is published.

### Building

```bash
cd desktop
npm ci
npm run check
npx tauri build
```

The Android app needs the native library first, see `.github/workflows/release.yml`.

### Contributing

Before a pull request, run in `core`:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

What to keep in mind so that older versions keep working is in
[Staying compatible](docs/implementing.md#staying-compatible).

## Security

- Connections between devices: QUIC with TLS 1.3. Both sides prove their key, so nobody in between,
  including relays, can read or change anything.
- Queue on the server: X25519, HKDF and AES-256-GCM for the one device that will read it, signed by
  the sender.
- The list of people and devices is signed by the server; devices check it with the key they learned
  when joining.
- Password of the dashboard: Argon2id, with growing waits after wrong attempts. A sign-in lasts 30
  days; changing the password ends all others.
- Keys are ordinary files in the app's own data folder, readable by your user account.

## License

- Everything in `core` (the library, the server and the Android bridge): MPL-2.0, see
  [core/LICENSE](core/LICENSE). Any program may use the library, also a closed one; changes to these
  files stay open.
- The rest, including the apps for Windows, Linux and Android: GPL-3.0, see [LICENSE](LICENSE).

## Acknowledgments

Inspired by [KDE Connect](https://kdeconnect.kde.org/).
