# Contributing

## A new language

1. Copy `locales/en.json` to `locales/<code>.json`. Use the Windows language code: `de`, `fr`, `pt-br`, `zh-cn`.
2. Translate the values. Keep the keys, and keep placeholders such as `{size}` and `{name}` exactly as they are.
3. Set `_name` to the language's own name ("Deutsch") and `_author` to you.
4. Run `cargo test`. A test checks that your file has every key and the same placeholders as English.
5. Open a pull request.

## A new program to clean

Add an XML file to `rules/` in the [CleanerML](https://github.com/bleachbit/bleachbit/tree/master/cleaners) format used by BleachBit. Look at `rules/system.xml` for a short example. Rules that remove personal data or cannot be undone need a `<warning>` element: they are then off by default. Run `cargo test` (every rule file must parse) and `swish scan --only=<your.option>` to preview.

## Mascot artwork

The pictures in `assets/mascot/` were cut out with `cargo run --release --example cutout -- grey|white|green <in.png> <out.png> [scale_div [x y w h]]`. If you add a new pose, remove its background with the same tool so every picture has a clean transparent edge, and keep it small.

## Code

- `cargo clippy --all-targets -- -D warnings` and `cargo test` must pass.
- This tool deletes files and registry keys. A change that deletes something new needs a test that proves it removes what it should and leaves its neighbours alone. Prefer the Recycle Bin or a backup when the user could want the data back.

## Screenshots

Set `SWISH_DEMO=1` before starting Swish to show made-up drives and hardware, so pictures do not leak your own PC.
