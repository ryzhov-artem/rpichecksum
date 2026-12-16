# rpichecksum-core

Compute the Castagnoli CRC32C of bytes in one call or in chunks. Add the library
with `cargo add rpichecksum-core`. Building from source needs Cargo and a C
compiler for the target. The build script generates the lookup table. Runtime
detection selects Arm CRC, x86 SSE4.2 or the portable scalar implementation.

```rust
use rpichecksum_core::{crc32c, crc32c_with_seed};
let first = crc32c(b"1234");
assert_eq!(crc32c_with_seed(first, b"56789"), crc32c(b"123456789"));
assert_eq!(crc32c(b"123456789"), 0xe3069283);
```

Pass the previous checksum as the seed. CRC detects accidental damage.
Use a cryptographic authenticator for adversarial input.

MIT licensed. See LICENSE-MIT.
