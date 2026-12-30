# Protocol

The source of truth is `core/zima-connect-net/src/proto.rs`. This page is the overview.

## Connections

[iroh](https://www.iroh.computer/) connects devices by their public key (Ed25519), over QUIC with
TLS 1.3. The application protocol is `zima-connect/1`. Devices on one network find each other with
mDNS; elsewhere iroh tries a direct path and falls back to a relay.

Devices that announce `keep` hold one connection for all requests while the app is in use. Older
ones (up to 0.5.5) open a connection for each request.

## Messages

Each request has its own two-way stream:

1. the request: length (4 bytes, big endian, at most 4 MB) and JSON with the field `t`,
2. for some requests, raw data right after it (`file`, `shelf_put`, `deposit` of a file),
3. the answer in the same form, for some requests followed by raw data (`shelf_get`, `fetch`, reading in `files`).

A request has to keep arriving: ten seconds without data end it. Raw data has no time limit.

| Between devices | |
|---|---|
| `pair` | pair two devices with a code, no server needed |
| `ping`, `battery` | is it there, how is it |
| `clipboard`, `open_url`, `notify`, `file` | send something |
| `ring`, `ring_stop` | find a device |
| `remote` | touchpad, keyboard, media keys |
| `sms`, `sms_push`, `phone`, `phone_push` | texts and calls of a phone |
| `files`, `screen` | files and screen another device shares; the screen (`watch`) is one lasting stream, see `screen.rs` |

| To the server | |
|---|---|
| `join`, `leave`, `rename`, `color` | membership |
| `sync` | the signed list of people, devices and rules, if it changed |
| `admin` | changes by a person who may manage the household |
| `shelf_put`, `shelf_list`, `shelf_get`, `shelf_delete` | the personal shelf |
| `deposit`, `inbox`, `fetch`, `ack` | the queue for devices that are off |

`changed` goes from the server to devices that announce `push`: something new, come and look.

## Versions

Unknown fields are skipped. Every answer may carry `about` with the level and the features (`can`)
of its sender; a new kind of request goes only to a device that announced it. An unknown request
is answered with an error with the code `unknown_request`. Errors have a `code` for programs and a
`message` for people.

## Interactive delivery

Use Node::start_interactive to require a decision in the receiving app. After the usual permission
checks, answer each ShareRequest once with Node::answer_share. Declining returns a not_allowed
response and a 120-second timeout returns no_answer. ShareClosed removes the dialog. The default
library entry point keeps the original event-driven behavior for existing integrations.

When a peer advertises file_ready, a file request can carry ready=true and an optional thumbnail.
The sender waits for an initial ok before streaming the body. The final ok confirms the receiver
finished saving the file. The thumbnail is base64 of two one-byte dimensions followed by RGB
pixels, at most 160 by 120. The receiver checks the exact length and re-encodes a PNG locally.
Only JPEG or PNG files up to 16 MiB within decoder limits get a thumbnail. Older senders can
stream immediately. The updated receiver still asks before writing. Older receivers use their
own policy. Transfer events carry byte counts, direction and state for Node::cancel_transfer.

## Who may do what

A device answers only devices it is paired with or that are in the same household, and in a
household only what the rules between the two people allow. Everybody else may only `pair` or, on a
server, `join`, both with a valid code.

## Queue

An item is encrypted for the receiving device (ephemeral X25519, HKDF-SHA256, AES-256-GCM; files in
64 KiB pieces) and signed by the sender together with sender, receiver and kind. The server sees
those, the size and the time. Files and clipboard text expire in 48 hours. Notification retention
defaults to 10 minutes and can be changed in the server dashboard. Both listing and fetching
enforce the deadline. The server also periodically prunes expired items.

The receiver checks the signature and permissions, then asks before saving queued files or copying
queued text. Explicit rejection removes the item from the queue. An unavailable app or a transient
storage failure leaves it eligible for another attempt. The sender only knows the server accepted
the queued item.
