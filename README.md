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

## Features

- **Built for AI Coding Workflows** *(inspired by [webjoaoneto/velocitty](https://github.com/webjoaoneto/velocitty))*:
  - **Live Agent Status & Smart Titles**: See at a glance when **Claude**, **Copilot**, **Agy**, or **OpenCode** is *Working*, *Waiting* for you, *Done*, or hit an *Error*, with tab titles that automatically reflect what the agent is doing.
  - **Resume, Fork & Pin Sessions**: Never lose a thread—jump back into previous AI sessions from **Overview (`F4`)**, **Fork** a conversation into a new direction, or **Pin** important sessions so they stay at the top.
  - **Instant Skill Launcher (`F6` / `Cmd+Shift+S` / `Ctrl+Shift+S`)**: Search and trigger your project or global AI skills in seconds—either as an editable draft or ready to run immediately.
  - **Projects Sidebar (`Cmd+B` / `Ctrl+Shift+B`) & Quick Search (`Cmd+K` / `F5`)**: Organize tabs and AI sessions by project and subtopic, spot sub-repos, and open `AGENTS.md`, `CLAUDE.md`, `CONTEXT.md`, or `README.md` right beside your terminal.
- **Mission-Control Tab Overview (`F4`) & Custom Saved Tabs (`F2` / `F3`)**: Preview every open tab in a live visual grid, or save named, color-coded tab presets with startup commands to spin up your favorite workspaces in one click.
- **Automatic Safety Visuals for SSH & Admin Sessions**: Tabs and the headerbar automatically change color for **remote (SSH)** and **root/admin** sessions—so you always know which machine and privilege level you're typing into—alongside running-command and background-attention indicators.
- **Flexible Splits & Tear-Off Windows**: Split panes vertically or horizontally, drag any tab to a window edge to split on the fly, or **detach** a tab into its own standalone window and **reattach** it later (`Cmd+Alt+N`/`R` or `Ctrl+Alt+N`/`R`).
- **Fast, Native GPU Performance**: Native GPU-accelerated rendering with zero Electron overhead, **Fira Code** bundled out of the box (with a **Disable Ligatures** toggle), and crisp pixel-aligned text.
- **18 Hand-Picked Themes (Light & Dark)**: High-contrast palettes built for long sessions—including adaptive Light/Dark themes (`Mint`, `Nord`, `Solarized`, `Tokyo Night`, `iTerm2`)—plus support for your own custom themes ([see below](#custom-palettes)).
- **Quality-of-Life Power Tools**: **Copy Last Output** in one click, **Copy on Select**, regex/case/whole-word **Find** (`Cmd+F` / `Ctrl+Shift+F`), **`Option`/`Alt+Click`** to reposition the cursor on long prompts, clickable URLs and `:line:col` local paths (`Cmd+Click` / `Ctrl+Click`), drag-and-drop file paths, and a live resize/zoom HUD.
- **Speaks Your Language**: Available in **47 languages** out of the box with automatic system locale detection.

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

- **KDE Plasma / KWin (Wayland) Outer Frame Artifact While Dragging**:
  - On Linux, Velocitty uses client-side decorations (CSD) with `WindowBackgroundAppearance::Transparent` (for rounded window corners) and `client_inset = 0` on `gpui` / `gpui_platform_linux` `0.3.0`. On KDE Plasma Wayland (KWin), this combination—alongside `gpui_platform_linux` `0.3.0` not setting an explicit Wayland opaque region (`wl_surface::set_opaque_region`) on transparent CSD surfaces—can cause KWin to render a faint thin rectangular outline around the window while dragging (especially noticeable with fractional scaling or KWin desktop effects such as *Blur*, *Translucency*, or Breeze's *Draw window outline*).
- **Live Light/Dark Switching with Running TUI Apps**:
  - Velocitty exports `COLORFGBG` at shell startup, answers `OSC 10` / `OSC 11` color queries, and repaints default foreground/background cells immediately when you switch themes. However, because `alacritty_terminal` (`0.26.0`) does not yet natively support **Mode 2031** (`CSI ? 2031 h` / `CSI ? 996 n` / `CSI ? 997 ; 1/2 n`) color-scheme change notifications, already-running TUI applications—as well as previously printed scrollback lines using explicit TrueColor RGB escapes—retain the colors chosen when they started until the app is restarted (or native Mode 2031 support lands upstream).

## License

Code: GPL-3.0-or-later (see [LICENSES/](LICENSES/)).
