//! CRC32C (Castagnoli) checksums with runtime dispatch between a portable
//! implementation and CPU instructions (AArch64 CRC, x86_64 SSE4.2).
//!
//! # Why the kernels are written in C
//!
//! The checksum kernels live in `c/` and are compiled by `build.rs`, although
//! Rust intrinsics with `#[target_feature]` could express them. This is
//! deliberate:
//!
//! - Each accelerated kernel is its own C translation unit compiled with its
//!   own ISA flag (`-march=armv8-a+crc`, `-msse4.2`), so optional instructions
//!   cannot leak into code that runs before runtime feature detection.
//! - Release checks inspect the binary for the expected CRC instructions, and
//!   C kernels give a stable, compiler-independent shape to inspect.
//! - The experimental PMULL folding kernels are C as well; keeping every
//!   kernel in one language keeps the build and the dispatch uniform.
//!
//! Rust owns everything else: safe slice-based APIs, feature detection,
//! backend selection, and tests against an independent Rust reference.
//!
//! # Incremental checksums
//!
//! The `seed` taken by the `*_with_seed` functions is the CRC32C returned for
//! the preceding data, not a raw register value. Pass `0` for the first chunk
//! and each result as the seed for the next:
//!
//! ```
//! use rpichecksum_core::{crc32c, crc32c_with_seed};
//!
//! let first = crc32c(b"hello ");
//! assert_eq!(crc32c_with_seed(first, b"world"), crc32c(b"hello world"));
//! ```

use std::ffi::OsStr;
use std::sync::OnceLock;

/// An implementation of CRC32C. Every backend produces identical results.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crc32cBackend {
    /// Portable slicing-by-8 implementation, available everywhere.
    Scalar,
    /// AArch64 CRC extension instructions (`crc32c*`).
    Aarch64Crc,
    /// x86_64 SSE4.2 `crc32` instruction.
    X86Sse42,
}

impl Crc32cBackend {
    /// Returns the backend's name as accepted by `RPICHECKSUM_BACKEND`, such
    /// as `aarch64-crc`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
            Self::X86Sse42 => "x86-sse42",
        }
    }
}

impl std::fmt::Display for Crc32cBackend {
    /// Formats the backend as its [`as_str`](Self::as_str) name.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BackendOverride {
    Auto,
    Scalar,
    Aarch64Crc,
    X86Sse42,
}

impl BackendOverride {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
            Self::X86Sse42 => "x86-sse42",
        }
    }
}

/// Environment variable that overrides automatic backend selection. It
/// accepts `auto`, `scalar`, `aarch64-crc`, or `x86-sse42`; see [`backend`].
pub const BACKEND_ENV: &str = "RPICHECKSUM_BACKEND";

extern "C" {
    fn rpichecksum_crc32c_scalar(seed: u32, data: *const u8, len: usize) -> u32;
}

#[cfg(rpichecksum_aarch64_crc_c)]
extern "C" {
    fn rpichecksum_crc32c_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
}

#[cfg(rpichecksum_x86_sse42_c)]
extern "C" {
    fn rpichecksum_crc32c_x86_sse42(seed: u32, data: *const u8, len: usize) -> u32;
}

/// Computes the CRC32C of `bytes` with the selected [`backend`].
#[must_use]
pub fn crc32c(bytes: &[u8]) -> u32 {
    crc32c_with_seed(0, bytes)
}

/// Continues a CRC32C over `bytes`, where `seed` is the CRC32C of all
/// preceding data (`0` to start). See [Incremental checksums](crate#incremental-checksums).
#[must_use]
pub fn crc32c_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    crc32c_with_seed_and_backend(seed, bytes, backend())
}

/// Computes the CRC32C of `bytes` with an explicit backend. A backend that
/// is unavailable on this CPU or build falls back to [`Crc32cBackend::Scalar`].
#[must_use]
pub fn crc32c_with_backend(bytes: &[u8], backend: Crc32cBackend) -> u32 {
    crc32c_with_seed_and_backend(0, bytes, backend)
}

/// Continues a CRC32C from `seed` (the CRC32C of the preceding data) with an
/// explicit backend, falling back to scalar if it is unavailable.
#[must_use]
pub fn crc32c_with_seed_and_backend(seed: u32, bytes: &[u8], backend: Crc32cBackend) -> u32 {
    match backend {
        Crc32cBackend::Scalar => crc32c_scalar_reference_with_seed(seed, bytes),
        Crc32cBackend::Aarch64Crc if aarch64_crc_runtime_available() => {
            crc32c_aarch64_with_seed(seed, bytes)
        }
        Crc32cBackend::Aarch64Crc => crc32c_scalar_reference_with_seed(seed, bytes),
        Crc32cBackend::X86Sse42 if x86_sse42_runtime_available() => {
            crc32c_x86_sse42_with_seed(seed, bytes)
        }
        Crc32cBackend::X86Sse42 => crc32c_scalar_reference_with_seed(seed, bytes),
    }
}

/// Computes the CRC32C of `bytes` with the portable implementation,
/// regardless of CPU features or `RPICHECKSUM_BACKEND`.
#[must_use]
pub fn crc32c_scalar_reference(bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(0, bytes)
}

/// Continues a CRC32C from `seed` (the CRC32C of the preceding data) with the
/// portable implementation.
#[must_use]
pub fn crc32c_scalar_reference_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    // SAFETY: the pointer and length come from a valid slice that outlives
    // the call, and the C function only reads `len` bytes from it. The
    // scalar kernel uses no optional CPU instructions.
    unsafe { rpichecksum_crc32c_scalar(seed, bytes.as_ptr(), bytes.len()) }
}

/// Returns the backend used by [`crc32c`] and [`crc32c_with_seed`].
///
/// The choice depends on `RPICHECKSUM_BACKEND` and CPU features, and is made
/// once per process: callers checksum data in chunks, and reading the
/// environment on every chunk is measurable overhead. Changing the variable
/// after the first call therefore has no effect.
#[must_use]
pub fn backend() -> Crc32cBackend {
    static BACKEND: OnceLock<Crc32cBackend> = OnceLock::new();
    *BACKEND.get_or_init(|| {
        select_backend(
            backend_override(),
            aarch64_crc_runtime_available(),
            x86_sse42_runtime_available(),
        )
    })
}

fn select_backend(
    request: BackendOverride,
    aarch64_crc_available: bool,
    x86_sse42_available: bool,
) -> Crc32cBackend {
    match request {
        BackendOverride::Auto if aarch64_crc_available => Crc32cBackend::Aarch64Crc,
        BackendOverride::Auto if x86_sse42_available => Crc32cBackend::X86Sse42,
        BackendOverride::Auto => Crc32cBackend::Scalar,
        BackendOverride::Scalar => Crc32cBackend::Scalar,
        BackendOverride::Aarch64Crc if aarch64_crc_available => Crc32cBackend::Aarch64Crc,
        BackendOverride::Aarch64Crc => Crc32cBackend::Scalar,
        BackendOverride::X86Sse42 if x86_sse42_available => Crc32cBackend::X86Sse42,
        BackendOverride::X86Sse42 => Crc32cBackend::Scalar,
    }
}

/// Returns the fastest backend available on this CPU and build, ignoring
/// `RPICHECKSUM_BACKEND`.
#[must_use]
pub fn detected_backend() -> Crc32cBackend {
    select_backend(
        BackendOverride::Auto,
        aarch64_crc_runtime_available(),
        x86_sse42_runtime_available(),
    )
}

/// Returns the backend requested through `RPICHECKSUM_BACKEND`, as its
/// name; `auto` when the variable is unset or unsupported.
#[must_use]
pub fn environment_override() -> &'static str {
    backend_override().as_str()
}

#[cfg(rpichecksum_aarch64_crc_c)]
fn crc32c_aarch64_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    // SAFETY: the pointer and length come from a valid slice, and callers
    // reach this only after aarch64_crc_runtime_available() confirmed the CRC
    // extension that the kernel's instructions require.
    unsafe { rpichecksum_crc32c_aarch64(seed, bytes.as_ptr(), bytes.len()) }
}

#[cfg(not(rpichecksum_aarch64_crc_c))]
fn crc32c_aarch64_with_seed(_seed: u32, _bytes: &[u8]) -> u32 {
    unreachable!("AArch64 CRC backend is not compiled")
}

#[cfg(rpichecksum_x86_sse42_c)]
fn crc32c_x86_sse42_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    // SAFETY: the pointer and length come from a valid slice, and callers
    // reach this only after x86_sse42_runtime_available() confirmed SSE4.2.
    unsafe { rpichecksum_crc32c_x86_sse42(seed, bytes.as_ptr(), bytes.len()) }
}

#[cfg(not(rpichecksum_x86_sse42_c))]
fn crc32c_x86_sse42_with_seed(_seed: u32, _bytes: &[u8]) -> u32 {
    unreachable!("x86_64 SSE4.2 backend is not compiled")
}

/// Reports whether the SSE4.2 backend is both compiled in and supported by
/// this CPU.
#[must_use]
pub fn x86_sse42_runtime_available() -> bool {
    x86_sse42_compiled() && x86_sse42_detected()
}

/// Reports whether this build includes the SSE4.2 backend.
#[must_use]
pub fn x86_sse42_compiled() -> bool {
    cfg!(rpichecksum_x86_sse42_c)
}

/// Reports whether this CPU supports SSE4.2; always `false` off x86_64.
#[cfg(target_arch = "x86_64")]
#[must_use]
pub fn x86_sse42_detected() -> bool {
    std::arch::is_x86_feature_detected!("sse4.2")
}

/// Reports whether this CPU supports SSE4.2; always `false` off x86_64.
#[cfg(not(target_arch = "x86_64"))]
#[must_use]
pub fn x86_sse42_detected() -> bool {
    false
}

/// Reports whether the AArch64 CRC backend is both compiled in and supported
/// by this CPU.
#[must_use]
pub fn aarch64_crc_runtime_available() -> bool {
    aarch64_crc_compiled() && aarch64_crc_detected()
}

/// Reports whether this build includes the AArch64 CRC backend.
#[must_use]
pub fn aarch64_crc_compiled() -> bool {
    cfg!(rpichecksum_aarch64_crc_c)
}

/// Reports whether this CPU has the AArch64 CRC extension; always `false`
/// off AArch64.
#[cfg(target_arch = "aarch64")]
#[must_use]
pub fn aarch64_crc_detected() -> bool {
    std::arch::is_aarch64_feature_detected!("crc")
}

/// Reports whether this CPU has the AArch64 CRC extension; always `false`
/// off AArch64.
#[cfg(not(target_arch = "aarch64"))]
#[must_use]
pub fn aarch64_crc_detected() -> bool {
    false
}

/// Reports whether this CPU has AArch64 PMULL. Informational only: no
/// backend uses PMULL yet.
#[cfg(target_arch = "aarch64")]
#[must_use]
pub fn aarch64_pmull_detected() -> bool {
    std::arch::is_aarch64_feature_detected!("pmull")
}

/// Reports whether this CPU has AArch64 PMULL. Informational only: no
/// backend uses PMULL yet.
#[cfg(not(target_arch = "aarch64"))]
#[must_use]
pub fn aarch64_pmull_detected() -> bool {
    false
}

/// Returns the unsupported environment value, if one was explicitly supplied.
///
/// Library callers retain the historical automatic fallback, while the CLI
/// uses this diagnostic to reject misspelled or unavailable backend names
/// instead of silently presenting them as `auto`. A value that is not valid
/// UTF-8 is unsupported too and is returned lossily converted.
#[must_use]
pub fn unsupported_backend_override() -> Option<String> {
    classify_backend_env(std::env::var_os(BACKEND_ENV).as_deref()).err()
}

/// Reads `RPICHECKSUM_BACKEND` once per process; see [`backend`]. Unsupported
/// values fall back to `auto`.
fn backend_override() -> BackendOverride {
    static OVERRIDE: OnceLock<BackendOverride> = OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        classify_backend_env(std::env::var_os(BACKEND_ENV).as_deref())
            .unwrap_or(BackendOverride::Auto)
    })
}

/// Interprets a raw `RPICHECKSUM_BACKEND` value. `var_os` is used rather
/// than `var` so a non-UTF-8 value is reported instead of looking unset.
fn classify_backend_env(value: Option<&OsStr>) -> Result<BackendOverride, String> {
    let Some(value) = value else {
        return Ok(BackendOverride::Auto);
    };
    value
        .to_str()
        .and_then(parse_backend_override)
        .ok_or_else(|| value.to_string_lossy().into_owned())
}

fn parse_backend_override(value: &str) -> Option<BackendOverride> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Some(BackendOverride::Auto),
        "scalar" => Some(BackendOverride::Scalar),
        "aarch64-crc" => Some(BackendOverride::Aarch64Crc),
        "x86-sse42" => Some(BackendOverride::X86Sse42),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn independent_rust_reference_with_seed(seed: u32, bytes: &[u8]) -> u32 {
        const CASTAGNOLI_REFLECTED: u32 = 0x82f6_3b78;
        let mut crc = !seed;

        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (CASTAGNOLI_REFLECTED & 0u32.wrapping_sub(crc & 1));
            }
        }

        !crc
    }

    fn deterministic_bytes(len: usize) -> Vec<u8> {
        let mut value = 0x1234_5678u32;
        let mut bytes = Vec::with_capacity(len);

        for _ in 0..len {
            value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            bytes.push((value >> 24) as u8);
        }

        bytes
    }

    #[test]
    fn backend_selection_honors_override_and_availability() {
        use BackendOverride as Request;
        use Crc32cBackend as Selected;

        assert_eq!(
            select_backend(Request::Auto, true, false),
            Selected::Aarch64Crc
        );
        assert_eq!(
            select_backend(Request::Auto, false, true),
            Selected::X86Sse42
        );
        assert_eq!(
            select_backend(Request::Auto, false, false),
            Selected::Scalar
        );
        assert_eq!(
            select_backend(Request::Scalar, true, true),
            Selected::Scalar
        );
        assert_eq!(
            select_backend(Request::Aarch64Crc, true, false),
            Selected::Aarch64Crc
        );
        assert_eq!(
            select_backend(Request::X86Sse42, false, true),
            Selected::X86Sse42
        );
        // An unavailable request falls back rather than claiming hardware.
        assert_eq!(
            select_backend(Request::Aarch64Crc, false, true),
            Selected::Scalar
        );
        assert_eq!(
            select_backend(Request::X86Sse42, true, false),
            Selected::Scalar
        );
    }

    #[test]
    fn backend_env_classification() {
        assert_eq!(classify_backend_env(None), Ok(BackendOverride::Auto));
        assert_eq!(
            classify_backend_env(Some(OsStr::new(" Scalar "))),
            Ok(BackendOverride::Scalar)
        );
        assert_eq!(
            classify_backend_env(Some(OsStr::new("x86-sse42"))),
            Ok(BackendOverride::X86Sse42)
        );
        assert_eq!(
            classify_backend_env(Some(OsStr::new("hardware"))),
            Err("hardware".to_owned())
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_backend_env_is_unsupported() {
        use std::os::unix::ffi::OsStrExt;

        // "scalar" followed by an invalid UTF-8 byte must not become auto.
        let value = OsStr::from_bytes(b"scalar\xff");
        assert_eq!(
            classify_backend_env(Some(value)),
            Err("scalar\u{fffd}".to_owned())
        );
    }

    #[test]
    fn backend_display_matches_environment_names() {
        for backend in [
            Crc32cBackend::Scalar,
            Crc32cBackend::Aarch64Crc,
            Crc32cBackend::X86Sse42,
        ] {
            assert_eq!(backend.to_string(), backend.as_str());
            assert!(parse_backend_override(backend.as_str()).is_some());
        }
    }

    #[test]
    fn backend_is_stable_across_calls() {
        assert_eq!(backend(), backend());
        assert_eq!(environment_override(), environment_override());
    }

    #[test]
    fn scalar_matches_independent_bitwise_reference() {
        let data = deterministic_bytes(4096 + 16);

        for len in 0..=4096 {
            for seed in [0, 0x1234_abcd] {
                assert_eq!(
                    crc32c_scalar_reference_with_seed(seed, &data[..len]),
                    independent_rust_reference_with_seed(seed, &data[..len]),
                    "len={len} seed={seed:#x}"
                );
            }
        }

        // Slicing-by-8 loads eight bytes at a time; cover every alignment.
        for offset in 1..16 {
            for len in [0, 1, 7, 8, 9, 15, 16, 17, 63, 64, 65, 4096] {
                let slice = &data[offset..offset + len];
                assert_eq!(
                    crc32c_scalar_reference(slice),
                    independent_rust_reference_with_seed(0, slice),
                    "offset={offset} len={len}"
                );
            }
        }
    }

    /// Every backend this machine can run. Tests iterate these explicitly
    /// rather than calling `crc32c`, whose backend depends on
    /// `RPICHECKSUM_BACKEND`, so hardware paths are covered whatever the
    /// environment of the test run.
    fn available_backends() -> Vec<Crc32cBackend> {
        let mut backends = vec![Crc32cBackend::Scalar];
        if aarch64_crc_runtime_available() {
            backends.push(Crc32cBackend::Aarch64Crc);
        }
        if x86_sse42_runtime_available() {
            backends.push(Crc32cBackend::X86Sse42);
        }
        backends
    }

    #[test]
    fn detected_hardware_backend_is_exercised() {
        // Guards against available_backends() silently testing scalar only.
        let detected = detected_backend();
        assert!(available_backends().contains(&detected));
    }

    #[test]
    fn known_crc32c_vector() {
        for backend in available_backends() {
            assert_eq!(
                crc32c_with_backend(b"123456789", backend),
                0xe306_9283,
                "{backend}"
            );
            assert_eq!(crc32c_with_backend(b"", backend), 0, "{backend}");
        }
    }

    #[test]
    fn every_backend_matches_independent_reference() {
        let data = deterministic_bytes(4096 + 16);

        for backend in available_backends() {
            for len in 0..=4096 {
                assert_eq!(
                    crc32c_with_seed_and_backend(0x1234_abcd, &data[..len], backend),
                    independent_rust_reference_with_seed(0x1234_abcd, &data[..len]),
                    "{backend} len={len}"
                );
            }

            // Kernels load several bytes at a time; cover every alignment.
            for offset in 1..16 {
                for len in (0..=64).chain([255, 256, 257, 4095, 4096]) {
                    let slice = &data[offset..offset + len];
                    assert_eq!(
                        crc32c_with_backend(slice, backend),
                        independent_rust_reference_with_seed(0, slice),
                        "{backend} offset={offset} len={len}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_backend_chains_seeds_across_any_split() {
        let data = deterministic_bytes(513);
        let expected = independent_rust_reference_with_seed(0, &data);

        for backend in available_backends() {
            for split in 0..=data.len() {
                let first = crc32c_with_backend(&data[..split], backend);
                assert_eq!(
                    crc32c_with_seed_and_backend(first, &data[split..], backend),
                    expected,
                    "{backend} split={split}"
                );
            }
        }
    }

    #[test]
    fn public_entry_points_match_reference() {
        // Whatever backend the environment selects, results must agree.
        let data = deterministic_bytes(8192);
        assert_eq!(
            crc32c(&data),
            independent_rust_reference_with_seed(0, &data)
        );
        assert_eq!(
            crc32c_with_seed(0x1234_abcd, &data),
            independent_rust_reference_with_seed(0x1234_abcd, &data)
        );
    }

    #[test]
    fn backend_override_parser_accepts_supported_values() {
        assert_eq!(parse_backend_override("auto"), Some(BackendOverride::Auto));
        assert_eq!(parse_backend_override("AUTO"), Some(BackendOverride::Auto));
        assert_eq!(
            parse_backend_override(" scalar "),
            Some(BackendOverride::Scalar)
        );
        assert_eq!(
            parse_backend_override("aarch64-crc"),
            Some(BackendOverride::Aarch64Crc)
        );
        assert_eq!(parse_backend_override("hardware"), None);
    }

    #[test]
    fn unavailable_backends_fall_back_to_matching_results() {
        // Requesting a backend this machine lacks must still be correct.
        let data = deterministic_bytes(257);
        let expected = independent_rust_reference_with_seed(0, &data);
        for backend in [
            Crc32cBackend::Scalar,
            Crc32cBackend::Aarch64Crc,
            Crc32cBackend::X86Sse42,
        ] {
            assert_eq!(crc32c_with_backend(&data, backend), expected, "{backend}");
        }
    }
}
