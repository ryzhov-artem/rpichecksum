#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crc32cBackend {
    Scalar,
    Aarch64Crc,
}

impl Crc32cBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BackendOverride {
    Auto,
    Scalar,
    Aarch64Crc,
}

impl BackendOverride {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
        }
    }
}

pub const BACKEND_ENV: &str = "RPICHECKSUM_BACKEND";

extern "C" {
    fn rpichecksum_crc32c_scalar(seed: u32, data: *const u8, len: usize) -> u32;
}

#[cfg(rpichecksum_aarch64_crc_c)]
extern "C" {
    fn rpichecksum_crc32c_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
}

pub fn crc32c(bytes: &[u8]) -> u32 {
    crc32c_with_seed(0, bytes)
}

pub fn crc32c_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    crc32c_with_seed_and_backend(seed, bytes, backend())
}

pub fn crc32c_with_backend(bytes: &[u8], backend: Crc32cBackend) -> u32 {
    crc32c_with_seed_and_backend(0, bytes, backend)
}

pub fn crc32c_with_seed_and_backend(seed: u32, bytes: &[u8], backend: Crc32cBackend) -> u32 {
    match backend {
        Crc32cBackend::Scalar => crc32c_scalar_reference_with_seed(seed, bytes),
        Crc32cBackend::Aarch64Crc if aarch64_crc_runtime_available() => {
            crc32c_aarch64_with_seed(seed, bytes)
        }
        Crc32cBackend::Aarch64Crc => crc32c_scalar_reference_with_seed(seed, bytes),
    }
}

pub fn crc32c_scalar_reference(bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(0, bytes)
}

pub fn crc32c_scalar_reference_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    unsafe { rpichecksum_crc32c_scalar(seed, bytes.as_ptr(), bytes.len()) }
}

pub fn backend() -> Crc32cBackend {
    select_backend(backend_override(), aarch64_crc_runtime_available())
}

fn select_backend(request: BackendOverride, aarch64_crc_available: bool) -> Crc32cBackend {
    match request {
        BackendOverride::Auto if aarch64_crc_available => Crc32cBackend::Aarch64Crc,
        BackendOverride::Auto => Crc32cBackend::Scalar,
        BackendOverride::Scalar => Crc32cBackend::Scalar,
        BackendOverride::Aarch64Crc if aarch64_crc_available => Crc32cBackend::Aarch64Crc,
        BackendOverride::Aarch64Crc => Crc32cBackend::Scalar,
    }
}

pub fn detected_backend() -> Crc32cBackend {
    if aarch64_crc_runtime_available() {
        Crc32cBackend::Aarch64Crc
    } else {
        Crc32cBackend::Scalar
    }
}

pub fn environment_override() -> &'static str {
    backend_override().as_str()
}

/// Returns the unsupported environment value, if one was explicitly supplied.
///
/// Library callers retain the historical automatic fallback, while the CLI
/// uses this diagnostic to reject misspelled or unavailable backend names
/// instead of silently presenting them as `auto`.
pub fn unsupported_backend_override() -> Option<String> {
    let value = std::env::var(BACKEND_ENV).ok()?;
    if parse_backend_override(&value).is_some() {
        None
    } else {
        Some(value)
    }
}

#[cfg(rpichecksum_aarch64_crc_c)]
fn crc32c_aarch64_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    unsafe { rpichecksum_crc32c_aarch64(seed, bytes.as_ptr(), bytes.len()) }
}

#[cfg(not(rpichecksum_aarch64_crc_c))]
fn crc32c_aarch64_with_seed(_seed: u32, _bytes: &[u8]) -> u32 {
    unreachable!("AArch64 CRC backend is not compiled")
}

pub fn aarch64_crc_runtime_available() -> bool {
    aarch64_crc_compiled() && aarch64_crc_detected()
}

pub fn aarch64_crc_compiled() -> bool {
    cfg!(rpichecksum_aarch64_crc_c)
}

#[cfg(target_arch = "aarch64")]
pub fn aarch64_crc_detected() -> bool {
    std::arch::is_aarch64_feature_detected!("crc")
}

#[cfg(not(target_arch = "aarch64"))]
pub fn aarch64_crc_detected() -> bool {
    false
}

#[cfg(target_arch = "aarch64")]
pub fn aarch64_pmull_detected() -> bool {
    std::arch::is_aarch64_feature_detected!("pmull")
}

#[cfg(not(target_arch = "aarch64"))]
pub fn aarch64_pmull_detected() -> bool {
    false
}

fn backend_override() -> BackendOverride {
    std::env::var(BACKEND_ENV)
        .ok()
        .and_then(|value| parse_backend_override(&value))
        .unwrap_or(BackendOverride::Auto)
}

fn parse_backend_override(value: &str) -> Option<BackendOverride> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Some(BackendOverride::Auto),
        "scalar" => Some(BackendOverride::Scalar),
        "aarch64-crc" => Some(BackendOverride::Aarch64Crc),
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
    fn known_crc32c_vector() {
        assert_eq!(crc32c(b"123456789"), 0xe306_9283);
    }

    #[test]
    fn empty_input_is_zero() {
        assert_eq!(crc32c(b""), 0);
    }

    #[test]
    fn incremental_seed_behavior_matches_single_pass() {
        assert_eq!(
            crc32c(b"hello rustdb"),
            crc32c_with_seed(crc32c(b"hello "), b"rustdb")
        );
    }

    #[test]
    fn every_incremental_split_matches_single_pass() {
        let data = deterministic_bytes(513);
        let expected = crc32c(&data);

        for split in 0..=data.len() {
            let first = crc32c(&data[..split]);
            assert_eq!(
                crc32c_with_seed(first, &data[split..]),
                expected,
                "split={split}"
            );
        }
    }

    #[test]
    fn selected_fixed_inputs_match_scalar_reference() {
        let inputs: &[&[u8]] = &[
            b"",
            b"a",
            b"abc",
            b"message digest",
            b"123456789",
            b"The quick brown fox jumps over the lazy dog",
        ];

        for input in inputs {
            assert_eq!(crc32c(input), crc32c_scalar_reference(input));
            assert_eq!(
                crc32c(input),
                independent_rust_reference_with_seed(0, input)
            );
        }
    }

    #[test]
    fn c_and_hardware_paths_match_independent_rust_reference() {
        for len in 0..=257 {
            let data = deterministic_bytes(len);
            let seed = 0x1234_abcd;
            let expected = independent_rust_reference_with_seed(seed, &data);
            assert_eq!(crc32c_scalar_reference_with_seed(seed, &data), expected);
            assert_eq!(crc32c_with_seed(seed, &data), expected);
        }
    }

    #[test]
    fn public_backend_matches_scalar_reference() {
        let data = deterministic_bytes(8192);
        assert_eq!(crc32c(&data), crc32c_scalar_reference(&data));
        assert_eq!(
            crc32c_with_seed(0x1234_abcd, &data),
            crc32c_scalar_reference_with_seed(0x1234_abcd, &data)
        );
    }

    #[test]
    fn lengths_through_4096_match_scalar_reference() {
        for len in 0..=4096 {
            let bytes = deterministic_bytes(len);
            assert_eq!(crc32c(&bytes), crc32c_scalar_reference(&bytes), "len={len}");
        }
    }

    #[test]
    fn unaligned_slices_match_scalar_reference() {
        let bytes = deterministic_bytes(4128);

        for offset in 1..=15 {
            for len in 0..=31 {
                let slice = &bytes[offset..offset + len];
                assert_eq!(
                    crc32c(slice),
                    crc32c_scalar_reference(slice),
                    "offset={offset} len={len}"
                );
            }

            let long_slice = &bytes[offset..offset + 4096];
            assert_eq!(
                crc32c(long_slice),
                crc32c_scalar_reference(long_slice),
                "long offset={offset}"
            );
        }
    }

    #[test]
    fn hardware_and_scalar_agree_when_crc_is_available() {
        if !aarch64_crc_runtime_available() {
            return;
        }

        let data = deterministic_bytes(32 * 1024 + 17);
        assert_eq!(detected_backend(), Crc32cBackend::Aarch64Crc);
        assert_eq!(
            crc32c_with_backend(&data, Crc32cBackend::Aarch64Crc),
            crc32c_with_backend(&data, Crc32cBackend::Scalar)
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
    fn unavailable_requested_hardware_falls_back_without_false_claim() {
        assert_eq!(
            select_backend(BackendOverride::Aarch64Crc, false),
            Crc32cBackend::Scalar
        );
        assert_eq!(
            select_backend(BackendOverride::Aarch64Crc, true),
            Crc32cBackend::Aarch64Crc
        );
    }

    #[test]
    fn explicit_backends_match_scalar_reference() {
        let data = deterministic_bytes(257);
        assert_eq!(
            crc32c_with_backend(&data, Crc32cBackend::Scalar),
            crc32c_scalar_reference(&data)
        );
        assert_eq!(
            crc32c_with_backend(&data, Crc32cBackend::Aarch64Crc),
            crc32c_scalar_reference(&data)
        );
    }
}
