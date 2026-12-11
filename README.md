# StepCue

**A teleprompter your screen recorder can't see.**

StepCue floats your script over your editor, right under the webcam. You read it; OBS, Zoom, Teams and
Loom record your screen without it. It is built for people who record coding tutorials and demos: every
step tells you what to **say**, what to **show**, the exact command to **run**, and what output to
**expect**, and you move through it with global hotkeys without leaving your editor.

> Demo GIF: "what you see" next to "what your viewers see" (coming with v0.1).

## Why StepCue

- **Hidden from capture, and proven.** StepCue uses the Windows setting that removes a window from screen capture,
  reads it back to confirm, and runs a self-test in your own OBS scene.
- **Steps, not a wall of text.** Talking points, the file to open, the command and the expected output, one step at a time.
- **Hands stay on the keyboard.** Global hotkeys for next/previous, scrolling, hiding, click-through and copying the command.
- **Plain Markdown.** Scripts live in git next to your code; edit them in your editor and StepCue reloads on save.
- **OBS aware.** Optional scene switching per step, and chapter markers while recording that become YouTube timestamps.
- **Free and open source** (MIT).

## Platform support

| Platform | Prompter | Hidden from capture |
|---|---|---|
| Windows 10 2004+ / Windows 11 | Yes | **Yes**, for recorders that capture through the desktop compositor (OBS Display Capture, Zoom, Teams, most others) |
| Older Windows 10 | Yes | No: recorders show a black box instead |
| macOS | Builds, untested | **Best effort only.** Recorders using ScreenCaptureKit (macOS 15.4+, including OBS, QuickTime, Zoom) can still capture the window. Run the self-test |
| Linux | Builds, untested | No |

Nothing can hide the window from a capture card, HDMI mirroring or a camera pointed at the screen.

## Install

v0.1 is not released yet. Build from source:

```bash
# Needs Node 20+, Rust (rustup), and on Windows the Visual Studio C++ build tools
npm install
npm run tauri build -- --debug --no-bundle   # or: npm run tauri dev
./target/debug/stepcue examples/quickstart.md
```

## Writing a script

~~~markdown
# Episode 3: Model gateway

## Retries with jitter
SCENE: Code
TIME: 1m30s
SAY:
- Retry only on throttling, never on validation errors
- Jitter stops every client retrying at the same moment
SHOW: src/gateway/retry.ts, lines 12–40
RUN: npm run smoke
EXPECT:
```text
primary: throttled (simulated)
fallback: haiku  ok
```
~~~

Every `##` heading is a step. Fields are `SAY:`, `SHOW:`, `RUN:`, `EXPECT:`, `NOTE:`, `SCENE:` and `TIME:`.
See [docs/script-format.md](docs/script-format.md) for the full format and
[examples/quickstart.md](examples/quickstart.md) for a script to try.

## Hotkeys

All hotkeys work while another app has focus. Change them in `settings.json` (see below).

| Action | Default |
|---|---|
| Next / previous step | `Ctrl + Alt + Shift + →` / `←` |
| Scroll the step down / up | `Ctrl + Alt + Shift + ↓` / `↑` |
| Copy the step's command (press again for the next one) | `Ctrl + Alt + Shift + C` |
| Hide / show the prompter | `Ctrl + Alt + Shift + H` |
| Click-through on / off | `Ctrl + Alt + Shift + T` |
| Reset timers | `Ctrl + Alt + Shift + R` |
| Settings and OBS self-test | `Ctrl + Alt + Shift + S` |
| Open a script | `Ctrl + Alt + Shift + O` |

The tray icon has the same actions, plus Quit. You can also drag a `.md` file onto the prompter.

## OBS self-test and integration

1. In OBS, open **Tools › WebSocket Server Settings**, enable the server and copy the password.
2. In StepCue, open settings (`Ctrl + Alt + Shift + S`), paste the password and press **Run self-test**.

The test fills the prompter with a marker colour, takes a screenshot of your current OBS scene, then briefly
allows capture and takes another as a control. **PASS** means the scene shows that part of your screen and the
prompter is not in it. It refuses to run while OBS is recording or streaming, because the control shot makes the
prompter visible to OBS for about a second.

With **Use OBS while stepping** on:

- a step with `SCENE: Name` switches OBS to that scene;
- while recording, each step change adds a chapter marker to the recording (Hybrid MP4 in OBS 30.2+) and a
  `mm:ss Title` line to `<script>.chapters.txt`, ready to paste into a YouTube description.

## Settings

Settings are stored in `%APPDATA%\dev.stepcue.app\settings.json` on Windows. The OBS password is stored there in
plain text. Set `STEPCUE_ALLOW_CAPTURE=1` to keep the window capturable, for screenshots of StepCue itself.

## What StepCue is not for

StepCue is production tooling for people presenting their own work. It is not built or supported for hiding help
during interviews, exams or anywhere the other side has asked you not to use notes. Its tray icon is always visible.

## Known issues

- The UI runs in WebView2, which uses about 190 MB of RAM on Windows (measured on a debug build). Reducing this is tracked.
- Hotkey changes need editing `settings.json`; there is no hotkey editor yet.

## Contributing

Issues and pull requests are welcome. The script parser is a separate crate,
[`crates/stepcue-script`](crates/stepcue-script), so other tools can read the same format.

```bash
cargo test --workspace   # parser, OBS client, self-test and settings tests
npm run typecheck
```

## License

[MIT](LICENSE)
