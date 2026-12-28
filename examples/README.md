# rSpot Examples

Run the `no-todo` example from the `app/` directory:

```sh
cargo run -- analyze ../examples/no-todo/rules.rspot ../examples/no-todo/sample
```

Expected behavior:

- Scans all `.txt` files recursively (`clean.txt`, `nested/checklist.txt`, `notes.txt`).
- Skips `ignored.md`.
- Prints aligned `[Warn]` and `[Error]` findings and exits with code `1` (due to `NO_FIXME`).
