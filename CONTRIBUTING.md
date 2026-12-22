# Contributing to Velocitty

Thank you for checking out **Velocitty** and for your interest in contributing!

## Issues Are Preferred Over Pull Requests

While **bug-fix** Pull Requests are accepted, **even for bugs the preferred way to contribute is to open a [GitHub Issue](https://github.com/carlosxfelipe/velocitty/issues) first rather than submitting a PR directly.**

Discussing bugs, ideas, and design direction in an issue first helps avoid duplicated effort and keeps review bandwidth manageable.

When opening an issue, it helps a lot if you include:
- **Platform & environment**: macOS (version, Apple Silicon / Intel) or Linux (distro, Wayland / X11), plus your shell (`bash`, `zsh`, `fish`, etc.).
- **What happened**: steps to reproduce a bug, expected behavior, and any logs or screenshots if applicable.
- **Feature ideas**: a clear description of the use case and why it fits Velocitty.

## Pull Request Guidelines

If you decide to open a Pull Request, please keep these rules in mind:

- **Bug fixes only — no new features**: Pull Requests must **never** be used to introduce new features or bypass the project roadmap. When opened, PRs should focus strictly on fixing bugs; feature requests and new ideas belong in a [GitHub Issue](https://github.com/carlosxfelipe/velocitty/issues).
- **Keep PRs small and humanly reviewable**: keep each PR focused on a single, well-scoped bug fix with a clear diff that a human maintainer can comfortably read and verify.
- **Do not open multiple PRs in a row**: please avoid submitting a batch of Pull Requests one after another. Wait for feedback or resolution on an open PR before opening another.
- **Discuss first when unsure**: if a fix touches behavior or architecture significantly, open an issue to align on the approach before writing code.
- **Verify locally**: run `cargo fmt --check`, `cargo check`, and `cargo test` before submitting, and state clearly which platforms you actually tested on (e.g. macOS, Linux Wayland/X11).

If you want to experiment freely with larger changes or customizations for your own workflow, you are always welcome to fork the repository under the terms of the [GPL-3.0-or-later](LICENSES/) license.

Thank you for understanding and helping improve Velocitty!
