<p align="center"><img src="assets/offhand.png" width="96" alt=""></p>
<h1 align="center">Offhand</h1>
<p align="center">AI agents work in your Windows apps in the background.<br>Your mouse, keyboard and focus stay yours.</p>
<p align="center"><a href="README.ru.md">Русская версия</a></p>

<p align="center"><img src="docs/demo.gif" width="886" alt="Two agent pointers fill in a form while the panel shows where they are"></p>

Offhand is a small floating panel and an MCP server. You pick the windows an agent may use. It sees them even when they are covered, clicks, types and drags in them, and shows its pointer right over the app. You keep working in another window.

- **Any MCP client.** Claude Code, Codex, Cursor, T3 Code, or the `oh` command line.
- **Works without the real mouse.** Commands go to the chosen window, not to the screen.
- **Eyes for apps without accessibility.** Snapshots of covered windows with offline OCR from Windows.
- **Coordinates, drag and drop, context menus**, not only named controls.
- **Several agents in several apps at once**, each with a pointer of its own.
- **History with undo** for text, checkboxes and selection.
- **Separate desktop** for apps that insist on a real pointer. Experimental, not tested end to end yet.
- **Small.** Two executables, about 1 MB together. No installer, browser engine, network access or telemetry.

## Start

You need Windows 11 x64.

1. Download the ZIP from [Releases](../../releases/latest), or [build it](#build), and unpack it to a permanent folder.
2. Run `Offhand.exe`, press **Choose a window** and switch on the ones agents may use.
3. Connect your agent.

The executables are not signed, so Windows may ask for confirmation on the first run.

### Connect an agent

Claude Code:

```powershell
claude mcp add --scope user offhand -- C:\Tools\Offhand\oh.exe mcp
```

Codex:

```powershell
codex mcp add offhand -- C:\Tools\Offhand\oh.exe mcp
```

Any other client, over stdio:

```json
{
  "mcpServers": {
    "offhand": { "command": "C:\\Tools\\Offhand\\oh.exe", "args": ["mcp"] }
  }
}
```

Then ask, for example: *"In the window I shared through Offhand, fill in the title and press Save."*

## The panel

<img src="docs/history-en.png" align="right" width="324" alt="The panel with one process and its action history">

Each row is a process open to agents: its icon, the last action, and a miniature of the window with live pointers. Click a row to bring that window up. The cross on its icon closes access.

**Pause** stops every agent at once, and so does <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Pause</kbd>. The clock icon opens the history. The round arrow undoes an action where that is possible, and refuses if the control has changed since then.

The minus hides the panel in the tray, and access stays open. The cross exits and closes access.

<br clear="right">

## Tools

| Tool | What it does |
| --- | --- |
| `oh_status` | Windows the user allowed, and whether Offhand is paused |
| `oh_inspect` | Controls of a window, with its dialogs and open menus |
| `oh_snapshot` | Picture of a window and, on request, recognized text with coordinates |
| `oh_act` | `point` `click` `double` `menu` `drag` `read` `set` `type` `key` `toggle` `select` `up` `down` |
| `oh_history` | Recent actions |
| `oh_undo` | Reverts a `set`, `toggle` or `select` by its number |
| `oh_open` | Opens an app on the separate desktop |

The same from a terminal:

```powershell
oh status
oh inspect save
oh --agent Nova set "Title" "Quarterly report"
oh --agent Nova click "Save"
oh snapshot window.png --find "Total"
oh undo 4
```

## How it works

| Way | When |
| --- | --- |
| Windows UI Automation | A control has a name and supports the action |
| Messages of classic controls | Win32 fields, buttons and checkboxes |
| Mouse and key messages to one window | Coordinates, canvases, browser pages |
| Real input in a child session | The separate desktop only |

If an app takes keyboard focus because of an action, Offhand hands it back to the window you were using and tells the agent. When it can't, it pauses.

Text is recognized by the engine built into Windows, on your computer, in the languages installed there.

## Limits

- **Apps that ask Windows for the real pointer** ignore background coordinates: many games, Tkinter, and drag and drop between programs. Named controls may still work. Otherwise use the separate desktop.
- **Key combinations** such as Ctrl+S work only on the separate desktop. Single keys work everywhere.
- **Apps running as administrator** are out of reach, unless Offhand runs that way too.
- **Focus can flicker.** Some apps activate themselves when their controls are used, and returning focus takes a few hundredths of a second.
- **Minimized windows** cannot be seen. Covered ones can.
- **Accepted is not done.** An agent should check the result after each step.

### Separate desktop

<img src="docs/desktop-en.png" align="right" width="324" alt="The panel explains the separate desktop and offers to turn it on">

Press **Separate desktop** in the panel to read about it and turn it on. Windows can run one more session of the same user, with its own desktop and pointer. Offhand starts agents' apps there, and real input inside does not touch yours. This needs Windows Pro, Enterprise or Education, and an administrator's consent once. After turning it on, sign out of Windows and sign in again: Windows opens this desktop without a password only for a sign-in that began later. If it still asks, enter your account password, the PIN does not work. There can be one such session at a time.

It is experimental: the code is complete, but it has not been tested end to end yet. Reports are welcome.

<br clear="both">

## Safety

- An agent reaches only the windows in the panel, plus the separate desktop if you started it.
- Fields marked as passwords are skipped, and typing into them is refused. Snapshots still show whatever the app draws.
- This is consent, not a sandbox. Any program of yours can already control your windows, and an agent with a terminal may have other ways too.
- Text inside a window is untrusted input for an agent. Share windows with that in mind.

## Build

Rust stable for MSVC and the Windows SDK.

```powershell
cargo build --release --locked
Copy-Item target/release/offhand.exe Offhand.exe
Copy-Item target/release/oh.exe oh.exe
```

Checks:

```powershell
cargo clippy --release --all-targets -- -D warnings
cargo test --release
python -X utf8 tests/smoke.py   # opens real windows, close Offhand first
```

## License

[MIT](LICENSE)
