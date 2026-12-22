# Project Guidelines (`velocitty`)

## Golden Rule: Translations (`src/i18n.rs` & `po/`)

**Before adding or changing any `tr(...)` string, ALWAYS search the `po/` directory (especially `po/pt_BR.po`) for an existing or similar `msgid`.**

- `src/i18n.rs` embeds `po/*.po` directly via `include_str!` and looks up exact `msgid` keys at runtime.
- Existing `msgid` entries may contain `_` mnemonic markers (e.g. `Use System _Font`, `_Copy`), so search flexibly when checking for existing keys (`grep -in` with partial words).

### Temporarily Deferred Locales

The following 7 `.po` files remain at the legacy 122/235 key set and were intentionally left out of the latest UI translation update (new strings fall back to English automatically at runtime):

- **Constructed languages:** `eo` (Esperanto), `ie` (Interlingue / Occidental) — deferred for a later dedicated pass.
- **Lower-resource / higher-variance locales:** `ban` (Balinese), `kab` (Kabyle), `kk` (Kazakh, ongoing Cyrillic/Latin orthographic transition), `oc` (Occitan, multiple competing norms), `ug` (Uyghur, Arabic RTL script with limited standardized UI terminology) — deferred until native review or stronger reference corpora are available to avoid unnatural machine-translated UI terms.

## Code Formatting (`rustfmt`)

- Always run `cargo fmt` after finishing all Rust code changes, and verify with `cargo fmt --check` before concluding.
