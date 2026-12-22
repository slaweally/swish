## What changes

## Why

## How it was checked

- [ ] `cargo test` passes
- [ ] `cargo clippy --all-targets -- -D warnings` is clean
- [ ] Any deletion or registry test only touches scratch folders or scratch keys, never real user data
- [ ] New text uses `t("key")` and the key is in `locales/en.json` and `locales/tr.json`
