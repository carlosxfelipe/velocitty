# Project Guidelines (`velocitty`)

## Golden Rule: Translations (`src/i18n.rs` & `po/`)

**Before adding or changing any `tr(...)` string, ALWAYS search the `po/` directory (especially `po/pt_BR.po`) for an existing or similar `msgid`.**

- `src/i18n.rs` embeds `po/*.po` directly via `include_str!` and looks up exact `msgid` keys at runtime.
- Existing `msgid` entries may contain `_` mnemonic markers (e.g. `Use System _Font`, `_Copy`), so search flexibly when checking for existing keys (`grep -in` with partial words).

## Code Formatting (`rustfmt`)

- Always run `cargo fmt` after finishing all Rust code changes, and verify with `cargo fmt --check` before concluding.
