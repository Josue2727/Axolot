# Local control (HTTP)

*[Español](CONTROL-LOCAL.md)*

With **Settings › Clips & OBS › Local control (HTTP)** turned on, Stream Deck, Bitfocus Companion, an
AutoHotkey shortcut or any script can take screenshots, start or stop recording and save clips
while you watch the console. It does the same as F12, F9 and the menu, but from outside the app.

- It only listens on `127.0.0.1`: no other device on your network can reach it.
- Only while there is video: with the capture card viewer open or a Remote Play stream running.
  If both are open, the first one answers; when it closes, the other takes over the port within
  a few seconds.
- Each request carries the **token** from Settings («Copy» button). «New token» creates another
  one and the old one stops working. Don't share it.
- The port is `38470` unless you set another one in Settings.

## Requests

The token goes in the `Authorization: Bearer <token>` header (or in `X-Axolot-Token`, or as
`?token=<token>` for tools that only take a URL).

| Request | Does |
|---|---|
| `GET /v1/status` | Says who is answering and what can be done |
| `POST /v1/screenshot` | Screenshot (capture card viewer) |
| `POST /v1/record/toggle` | Starts or stops recording the session (OBS) |
| `POST /v1/record/start`, `POST /v1/record/stop` | Only starts or only stops |
| `POST /v1/clip?seconds=30` | Clip of the last seconds (without `seconds`, 30; up to 300) |
| `POST /v1/report/start?minutes=5` | Performance report (1 to 30 min; without `minutes`, 5) |
| `POST /v1/report/stop` | Stops the report and saves it |
| `POST /v1/marker` | Marker in the report (like F10) |

JSON responses:

- `202 {"ok":true}`: the command was done or queued. What happens next (for example «Clip
  saved») shows up in the window's notices, as with the keyboard.
- `200` on `/v1/status`:
  `{"ok":true,"api":1,"source":"capture","recording":false,"screenshots":true,"clips":true,"measuring":false}`.
  `source` is `capture` or `remote_play`; `recording` is `null` while OBS hasn't answered;
  `measuring` says whether a performance report is being measured.
- `409 {"ok":false,"error":"…"}`: not possible there. `screenshots_unavailable` in Remote Play
  (there the console takes screenshots with its Create button), `clips_unavailable` or
  `recording_unavailable` without OBS, `recording_state_unknown` if it isn't known yet whether
  OBS is recording (use `toggle` or try again in a few seconds).
- `401` without the token or with an old one, `403` if the `Host` isn't `127.0.0.1`/`localhost`,
  `404`, `405` (wrong method) and `400`.

## Examples

PowerShell:

```powershell
$t = "<token>"
Invoke-RestMethod -Method Post "http://127.0.0.1:38470/v1/clip?seconds=60" `
  -Headers @{ Authorization = "Bearer $t" }
```

curl:

```sh
curl -X POST -H "Authorization: Bearer <token>" http://127.0.0.1:38470/v1/screenshot
curl -H "Authorization: Bearer <token>" http://127.0.0.1:38470/v1/status
```

**Stream Deck:** with a web request plugin (for example «API Ninja» or «Web Requests»), a `POST`
action to the URL with the `Authorization` header. **Bitfocus Companion:** the «Generic: HTTP
Requests» module, POST action with the same header.

## Limits

- One request at a time and at most 8 KB; anything that takes more than 2 seconds to arrive is
  dropped.
- No HTTPS: it isn't needed, because nothing leaves the PC.
- There are no commands for live streaming: going live asks for confirmation in the window.
