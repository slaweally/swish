# Languages

Each file is one language: `en.json`, `tr.json`, ... The file name is the language code.

- Keys starting with `_` are information (`_name` is shown in the language list, `_author` next to it).
- Every other key is a text in the window. `en.json` is the reference and the fallback: a key missing in your file shows in English.
- Keep placeholders like `{size}` as they are. They are filled in by the program.
- `rule.<cleaner>.<option>` keys translate the names of cleaning options. A missing one falls back to the English name from the rule file.

Test your file: put it in `locales/`, run `cargo test`, then start Swish and pick it in Settings. To try a file without building, use Settings, Load language file.
