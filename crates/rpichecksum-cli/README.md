# rpichecksum-cli

Install the `rpichecksum` command with `cargo install --locked rpichecksum-cli`.
Source builds need Rust, Cargo and a target C compiler for rpichecksum-core.

```sh
rpichecksum --version
rpichecksum info
printf %s 123456789 | rpichecksum crc32c -
rpichecksum manifest create ./data --output ./data.jsonl
rpichecksum manifest verify ./data.jsonl
```

Expect `e3069283` for the stdin example. Inspect `crc32c_backend` for the selected
implementation. Set `RPICHECKSUM_BACKEND=scalar` for a portable comparison.
CRC detects accidental corruption and provides no authentication.

MIT licensed. See LICENSE-MIT.
