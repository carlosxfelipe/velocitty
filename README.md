# Terminal Velocitty (Rust + GPUI Fork) 🖥️🦀⚡

> **Note:** This repository ([github.com/carlosxfelipe/velocitty](https://github.com/carlosxfelipe/velocitty)) is a **fork rewritten from scratch in Rust** using **[GPUI](https://gpui.rs)** (`gpui.rs`), `alacritty_terminal`, and `portable-pty`, based on [Linux Mint's Velocitty](https://github.com/xapp-project/velocitty) (originally written in Python + GTK4/Libadwaita/VTE).

Built primarily for **macOS** (Metal + native AppKit integration), with **Linux** support (**Wayland & X11** via wgpu):

- **macOS (primary)**: Native `NSMenu` context/main menus, translucent blurred Preferences sidebar, native `NSAlert` close confirmation, live `NSColor` accent syncing, and `libproc` / `sysctl` session & CWD detection.
- **Linux (Wayland & X11)**: GPUI `AnchoredPopup` menus, client-side decorations (CSD) with rounded corners, `gsettings` live accessibility text scaling, `/proc` session & CWD detection, and `.deb` / `.rpm` / `.tar.gz` packaging.
- **Windows**: Untested (basic ConPTY / Direct3D scaffolding only; not yet tested on Windows, and Unix-specific features such as session/activity highlighting, Copy Last Output, live CWD tracking, and OS locale detection are not implemented).

## Screenshots

### macOS

<p align="center">
  <img src="preview/light.png" alt="Velocitty Light Theme (macOS)" width="49%">
  <img src="preview/overview.png" alt="Velocitty Tab Overview Dark (macOS)" width="49%">
</p>
<p align="center">
  <img src="preview/blue.png" alt="Velocitty Blue Palette (macOS)" width="49%">
  <img src="preview/green.png" alt="Velocitty Green Palette (macOS)" width="49%">
</p>

### Linux

<p align="center">
  <img src="preview/linux-light.png" alt="Velocitty on Linux Mint (Light)" width="49%">
  <img src="preview/linux-dark.png" alt="Velocitty on Linux Mint (Dark)" width="49%">
</p>

## Philosophy

- **Intuitive** — clean, distraction-free terminal surface with just the chrome you need
- **Just enough configuration to feel at home** — palettes, fonts, cursor, scrolling, and shell behavior
- **Simple and easy to use**
- **Built around organizing your tabs** — name, color, assign startup commands, and restore important tabs effortlessly

## Features

- **GPU-Accelerated Rendering**: Powered by GPUI (`gpui` + `gpui_platform`), `alacritty_terminal`, and `portable-pty`
- **18 Built-in Palettes** (`.palette` INI format with Light / Dark / System variants & WCAG AA contrast):
  - `Espresso`, `Mint`, `Nord`, `Solarized`, `Tokyo Night`, `Catppuccin Mocha`, `Dracula`, `Monokai`, `Afterglow`, `Morada`, `Elio`, `iTerm2`, and `01-*` themes
  - Custom `.palette` files supported (see [Custom Palettes](#custom-palettes))
- **Tab Organization & Restoration (`F2` / `F3`)**:
  - Press `F2` (or right-click a tab) to give a tab a custom name, color swatch, startup command, or mark it as a **Startup Tab**
  - Press `F3` to view, reorder, remove, and reopen saved Custom Tabs (`tabs.json`)
- **Tab Overview (`F4`)**: Live grid preview of all open tabs
- **Bundled Fira Code & Ligature Control**: Bundles **Fira Code** (`Regular`, `Medium`, `SemiBold`, `Bold`, `Light`) as the default terminal font on macOS and Linux (with pixel-snapped cells on Linux), plus a **Disable Ligatures** toggle in `Preferences → Text` (enabled by default)
- **Split Panes**: Vertical/horizontal split panes (`Cmd+D` / `Cmd+Shift+D` on macOS, `Ctrl+Shift+D` / `Ctrl+Shift+E` on Linux/Windows), draggable split dividers (double-click to reset `50/50`), directional/cyclic focus navigation, and drag-a-tab onto the terminal canvas edges to split
- **Detach / Reattach Tab Windows**: Pop a tab (or split group) out into a clean standalone terminal window (`Cmd+Alt+N` / `Ctrl+Alt+N`) and reattach it back to the main window (`Cmd+Alt+R` / `Ctrl+Alt+R`)
- **Session & Activity Highlighting**:
  - Tints the tab and headerbar during **SSH/remote** sessions and **root/admin** sessions
  - Subtle wash over active tabs while a command is running
  - Visual bell flash & background tab attention indicator
- **Terminal Extras**:
  - Regex / case-sensitive / whole-word / wrap-around **Find** bar (`Cmd+F` on macOS, `Ctrl+Shift+F` on Linux/Windows)
  - **Copy on Select** toggle (`Preferences → Scrolling`), plus **Copy Last Output** from the context menu
  - Full TUI mouse reporting (`?1000h`, `?1002h` drag, `?1003h` motion, `?1005h` UTF-8, `?1006h` SGR), focus reporting (`?1004h`), and `Option+Click` / `Alt+Click` prompt cursor positioning
  - Clickable links (`Cmd+Click` on macOS, `Ctrl+Click` on Linux/Windows) for OSC 8 hyperlinks, URLs, `file://` URIs, and existing local file paths (including `:line:col`)
  - Drag-and-drop files/folders onto the terminal (quotes paths automatically and prepends `cd ` for a folder on an empty prompt)
  - Resize & zoom HUD indicator
- **Internationalization (`po/*.po`)**:
  - Embeds all 47 translation files from `po/` and automatically detects the system locale
- **AI & Coding Agents Integration** *(inspired by [webjoaoneto/velocitty](https://github.com/webjoaoneto/velocitty))*:
  - **Dedicated Preferences Tab (`AI & Agents`)**: Enable/disable AI features, choose your default CLI agent (`Claude`, `Copilot`, `Agy`, `OpenCode`) with live `PATH` detection, and configure every behavior below from one place
  - **Live Agent Activity & Smart Tab Titles**: Opt-in hook integration (`velocitty agent-hook`) for **Claude Code**, **GitHub Copilot CLI**, and **Agy** — plus heuristic PTY/title fallback — showing subtle `Working`, `Waiting`, `Done`, and `Error` status indicators in tabs, the headerbar, and `F4` Overview, and optionally adopting concise task titles without overriding custom tab names
  - **Skill Launcher (`F6` / `Cmd+Shift+S` on macOS, `Ctrl+Shift+S` on Linux/Windows)**: Discovers `SKILL.md` skills across project, shared, and global directories (`~/.agents/skills`, `~/.claude/skills`, `~/.copilot/skills`) and launches them in **Stage Draft** (waits for the agent TUI and pastes the prompt via bracketed paste without submitting) or **Run Immediately** mode, reusing an idle tab in the same directory when available
  - **AI Session History (`Resume` & `Fork`)**: Automatically tracks AI agent sessions (`ai_sessions.json`) so you can **Resume** (`--resume` / `--continue`), **Fork** (`--fork-session` for Claude), or **Pin** recent sessions directly from `F4` Overview or the terminal context menu
  - **Optional Projects Sidebar (`Cmd+B` on macOS, `Ctrl+Shift+B` on Linux/Windows; Quick Search `Cmd+K` / `Ctrl+Shift+K` / `F5`)**: Off by default to keep the terminal minimal; enable it in `Preferences → AI & Agents` along with your **Workspace Folders** to group open tabs and recent AI sessions by project and collapsible **subtopics**, browse nested **sub-repositories** (`harness/` & `repos/`), reorder/color/hide projects, **create new projects**, and view/scaffold `AGENTS.md`, `CLAUDE.md`, `CONTEXT.md`, and `README.md` docs (with CLI flags `--workspace-root`, `--context`, `--agent`)

### Themes & Palettes

<p align="center">
  <img src="preview/preferences.png" alt="Velocitty Preferences — Appearance & Palettes" width="75%">
</p>

#### Custom Palettes

You can add your own `.palette` themes (or override built-in ones by using the same filename, such as `Espresso.palette`) by placing `.palette` files in:

- **macOS:** `~/Library/Application Support/org.x.velocitty/palettes/` (or `~/.local/share/velocitty/palettes/`)
- **Linux:** `~/.local/share/velocitty/palettes/` (or `/usr/share/velocitty/palettes/`)

Palettes use the INI format in [`data/palettes/`](data/palettes/) — see [`data/palettes/Espresso.palette`](data/palettes/Espresso.palette) for a single-theme palette (`[Palette]`) or [`data/palettes/Mint.palette`](data/palettes/Mint.palette) for a dual-variant palette (`[Light]` and `[Dark]`). Custom palettes are loaded at startup, so restart Velocitty after adding or editing a file for it to appear in **Preferences → Appearance**.

## Installation

### macOS (Homebrew)

```bash
brew install carlosxfelipe/tap/velocitty
```

> **Note:** On newer Homebrew versions (6.0+), third-party taps require explicit trust before Homebrew loads their casks. If Homebrew reports that tap trust is required, trust this cask first (or trust the entire tap with `brew trust carlosxfelipe/tap`) and re-run the install command:
>
> ```bash
> brew trust --cask carlosxfelipe/tap/velocitty
> ```

Or download the `.dmg` directly from [GitHub Releases](https://github.com/carlosxfelipe/velocitty/releases). Before opening it, you can check that the output of this command matches the SHA-256 shown next to the file on the release page:

```bash
shasum -a 256 Velocitty-*.dmg
```

The app is not notarized by Apple, so macOS blocks it the first time you open it. To allow only this app, go to **System Settings → Privacy & Security** and click **Open Anyway**.

You can also build the app yourself, see [Packaging (macOS)](#packaging-macos).

### Fedora Linux (`.rpm`)

Download `velocitty-<version>-1.<arch>.rpm` (e.g., `x86_64` or `aarch64`) from [GitHub Releases](https://github.com/carlosxfelipe/velocitty/releases/latest) and install with `dnf`:

```bash
sudo dnf install ./velocitty-*.rpm
```

### Debian / Ubuntu / Linux Mint (`.deb`)

Download `velocitty_<version>_<arch>.deb` (e.g., `amd64` or `arm64`) from [GitHub Releases](https://github.com/carlosxfelipe/velocitty/releases/latest) and install with `apt`:

```bash
sudo apt install ./velocitty_*.deb
```

### Portable Linux Install (Any Distro — `~/.local`, No `sudo`)

Download `Velocitty-<version>-linux-<arch>.tar.gz` from [GitHub Releases](https://github.com/carlosxfelipe/velocitty/releases/latest), extract it, and run `install.sh` (installs the binary, `.desktop` launcher, and icons into `~/.local`):

```bash
tar -xzf Velocitty-*-linux-*.tar.gz
cd Velocitty-*-linux-*
./install.sh
```

## Building and Running with Rust

### Prerequisites

- **Rust toolchain** (`rustup` / `cargo`, Rust edition 2024 — tested with `rustc 1.100+`, minimum `1.85+`)
- **macOS**: Xcode Command Line Tools (`xcode-select --install`)
- **Linux**: `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libxcb1-dev`, `libwayland-dev` / `libx11-dev`, `libfreetype-dev`, `libfontconfig-dev`, `libssl-dev`, Vulkan/Mesa drivers
- **Windows** *(untested)*: Visual Studio MSVC Build Tools

### Clone

```bash
git clone https://github.com/carlosxfelipe/velocitty.git
cd velocitty
```

### Cargo Commands

```bash
# Type-check the project
cargo check

# Run unit and PTY integration tests
cargo test

# Run in debug mode
cargo run

# Run in release mode (recommended for daily use)
cargo run --release

# Build an optimized release binary (target/release/velocitty)
cargo build --release

# Install locally into ~/.cargo/bin/velocitty
cargo install --path .
```

### Packaging (macOS)

Build a standalone `Velocitty.app` bundle and `.dmg` disk image (with generated `app.icns` from `data/velocitty.svg` and ad-hoc `codesign`), plus a `.dmg.sha256` checksum file:

```bash
./build_mac.sh
```

Optional flags:

```bash
./build_mac.sh --no-dmg       # Only build Velocitty.app
./build_mac.sh --universal    # Build universal binary (arm64 + x86_64)
```

### Packaging (Linux)

Build a portable `.tar.gz` bundle (with `install.sh`, `.desktop` entry, and icon), a `.deb` package, an `.rpm` package (for Fedora / RPM-based distributions), and an `.AppImage` in `dist/`:

```bash
./build_linux.sh
```

Optional flags:

```bash
./build_linux.sh --no-deb       # Skip .deb package creation
./build_linux.sh --no-rpm       # Skip .rpm package creation
./build_linux.sh --no-tar       # Skip .tar.gz archive creation
./build_linux.sh --no-appimage  # Skip .AppImage package creation
./build_linux.sh --install      # Install locally into ~/.local
```

### CLI Options

Pass options directly to the compiled binary or via `cargo run -- ...`:

```bash
cargo run --release -- --working-directory ~/Projects --title "Dev"
cargo run --release -- -e htop
```

```text
velocitty [OPTIONS] [-- COMMAND...]
  -d, --working-directory DIR   Start in DIR
  -T, --title TITLE             Give the initial tab a custom title
  -e, --command COMMAND         Run COMMAND instead of the shell
      --new-window              Open a new window
      --tab                     Open in a tab
      --workspace-root DIR      Include DIR as a workspace root for projects
      --context PROJECT         Select/open a matching project on startup
      --agent NAME              Override default AI agent (claude, copilot, agy, opencode)
```

## Keyboard Shortcuts

| Action                   | macOS                                  | Linux / Windows                    |
| ------------------------ | -------------------------------------- | ---------------------------------- |
| New Tab                  | `Cmd+T`                                | `Ctrl+Shift+T`                     |
| New Window               | `Cmd+N`                                | `Ctrl+Shift+N`                     |
| Close Pane / Tab         | `Cmd+W`                                | `Ctrl+Shift+W`                     |
| Split Vertically         | `Cmd+D`                                | `Ctrl+Shift+D`                     |
| Split Horizontally       | `Cmd+Shift+D`                          | `Ctrl+Shift+E`                     |
| Focus Pane (Directional) | `Cmd+Alt+Arrows`                       | `Ctrl+Alt+Arrows`                  |
| Next / Previous Pane     | `Cmd+]` / `Cmd+[`                      | `Ctrl+Alt+]` / `Ctrl+Alt+[`        |
| Customize Tab            | `F2`                                   | `F2`                               |
| View Custom Tabs         | `F3`                                   | `F3`                               |
| View All Tabs (Overview) | `F4`                                   | `F4`                               |
| Projects Sidebar         | `Cmd+B`                                | `Ctrl+Shift+B`                     |
| Search Projects          | `Cmd+K` / `F5`                         | `Ctrl+Shift+K` / `F5`              |
| Skill Launcher           | `Cmd+Shift+S` / `F6`                   | `Ctrl+Shift+S` / `F6`              |
| Main Menu                | `F10`                                  | `F10`                              |
| Full Screen              | `Ctrl+Cmd+F` / `F11`                   | `F11`                              |
| Preferences              | `Cmd+,`                                | `Ctrl+,`                           |
| Keyboard Shortcuts       | `Cmd+/` / `Cmd+Shift+?`                | `Ctrl+Shift+?`                     |
| Quit                     | `Cmd+Q`                                | `Ctrl+Shift+Q`                     |
| Copy / Paste             | `Cmd+C` / `Cmd+V`                      | `Ctrl+Shift+C` / `Ctrl+Shift+V`    |
| Select All               | `Cmd+A`                                | `Ctrl+Shift+A`                     |
| Find                     | `Cmd+F`                                | `Ctrl+Shift+F`                     |
| Zoom In / Out / Reset    | `Cmd++` / `Cmd+=` / `Cmd+-` / `Cmd+0`  | `Ctrl++` / `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |
| Previous Tab             | `Ctrl+Shift+Tab` / `Cmd+Shift+[` / `Ctrl+PageUp`   | `Ctrl+Shift+Tab` / `Ctrl+PageUp`   |
| Next Tab                 | `Ctrl+Tab` / `Cmd+Shift+]` / `Ctrl+PageDown`       | `Ctrl+Tab` / `Ctrl+PageDown`       |
| Last Active Tab          | `Ctrl+End`                             | `Ctrl+End`                         |
| Move Tab Left / Right    | `Ctrl+Shift+PageUp` / `Ctrl+Shift+PageDown`        | `Ctrl+Shift+PageUp` / `Ctrl+Shift+PageDown` |
| Detach / Reattach Tab    | `Cmd+Alt+N` / `Cmd+Alt+R`                          | `Ctrl+Alt+N` / `Ctrl+Alt+R`        |
| Switch to Tab 1–9        | `Cmd+1..9` / `Alt+1..9`                | `Alt+1..9`                         |
| Switch to Tab 10         | `Alt+0`                                | `Alt+0`                            |

## Known Limitations

- **Live Light/Dark Switching with Running TUI Apps**:
  - Among the built-in palettes, `Mint`, `Nord`, `Solarized`, `Tokyo Night`, and `iTerm2` include both `[Light]` and `[Dark]` variants; the remaining built-in palettes are dark-only.
  - Velocitty exports `COLORFGBG` at shell startup, answers `OSC 10` / `OSC 11` color queries, and repaints default foreground/background cells immediately when you switch themes. However, because `alacritty_terminal` (`0.26.0`) does not yet natively support **Mode 2031** (`CSI ? 2031 h` / `CSI ? 996 n` / `CSI ? 997 ; 1/2 n`) color-scheme change notifications, already-running TUI applications—as well as previously printed scrollback lines using explicit TrueColor RGB escapes—retain the colors chosen when they started until the app is restarted (or native Mode 2031 support lands upstream).

## License

Code: GPL-3.0-or-later (see [LICENSES/](LICENSES/)).
