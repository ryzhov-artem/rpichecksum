#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crc32cBackend {
    Scalar,
    Aarch64Crc,
    Aarch64Pmull,
}

impl Crc32cBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
            Self::Aarch64Pmull => "aarch64-pmull",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BackendOverride {
    Auto,
    Scalar,
    Aarch64Crc,
    Aarch64Pmull,
}

impl BackendOverride {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
            Self::Aarch64Pmull => "aarch64-pmull",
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

#[cfg(rpichecksum_aarch64_pmull_c)]
extern "C" {
    fn rpichecksum_pmull_clmul64(a: u64, b: u64, out: *mut u64);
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
        Crc32cBackend::Aarch64Pmull if aarch64_pmull_runtime_available() => {
            crc32c_pmull_with_seed(seed, bytes)
        }
        Crc32cBackend::Aarch64Pmull => crc32c_best_non_pmull_with_seed(seed, bytes),
    }
}

pub fn crc32c_scalar_reference(bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(0, bytes)
}

pub fn crc32c_scalar_reference_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    unsafe { rpichecksum_crc32c_scalar(seed, bytes.as_ptr(), bytes.len()) }
}

pub fn backend() -> Crc32cBackend {
    match backend_override() {
        BackendOverride::Auto => detected_backend(),
        BackendOverride::Scalar => Crc32cBackend::Scalar,
        BackendOverride::Aarch64Crc => {
            if aarch64_crc_runtime_available() {
                Crc32cBackend::Aarch64Crc
            } else {
                Crc32cBackend::Scalar
            }
        }
        BackendOverride::Aarch64Pmull => {
            if aarch64_pmull_runtime_available() {
                Crc32cBackend::Aarch64Pmull
            } else if aarch64_crc_runtime_available() {
                Crc32cBackend::Aarch64Crc
            } else {
                Crc32cBackend::Scalar
            }
        }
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

#[cfg(rpichecksum_aarch64_crc_c)]
fn crc32c_aarch64_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    unsafe { rpichecksum_crc32c_aarch64(seed, bytes.as_ptr(), bytes.len()) }
}

#[cfg(not(rpichecksum_aarch64_crc_c))]
fn crc32c_aarch64_with_seed(_seed: u32, _bytes: &[u8]) -> u32 {
    unreachable!("AArch64 CRC backend is not compiled")
}

fn crc32c_pmull_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    // Until the PMULL CRC algorithm lands, this path proves PMULL execution and
    // delegates checksum calculation to the existing backend.
    let _ = aarch64_pmull_probe_passes();
    crc32c_best_non_pmull_with_seed(seed, bytes)
}

fn crc32c_best_non_pmull_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    if aarch64_crc_runtime_available() {
        crc32c_aarch64_with_seed(seed, bytes)
    } else {
        crc32c_scalar_reference_with_seed(seed, bytes)
    }
}

pub fn aarch64_crc_runtime_available() -> bool {
    aarch64_crc_compiled() && aarch64_crc_detected()
}

pub fn aarch64_crc_compiled() -> bool {
    cfg!(rpichecksum_aarch64_crc_c)
}

pub fn aarch64_pmull_runtime_available() -> bool {
    aarch64_pmull_compiled() && aarch64_pmull_detected()
}

pub fn aarch64_pmull_compiled() -> bool {
    cfg!(rpichecksum_aarch64_pmull_c)
}

pub fn aarch64_pmull_probe_passes() -> bool {
    aarch64_pmull_runtime_available() && pmull_clmul64(0b11, 0b11) == [0b101, 0]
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

#[cfg(rpichecksum_aarch64_pmull_c)]
fn pmull_clmul64(a: u64, b: u64) -> [u64; 2] {
    let mut out = [0u64; 2];
    unsafe {
        rpichecksum_pmull_clmul64(a, b, out.as_mut_ptr());
    }
    out
}

#[cfg(not(rpichecksum_aarch64_pmull_c))]
fn pmull_clmul64(_a: u64, _b: u64) -> [u64; 2] {
    unreachable!("AArch64 PMULL probe is not compiled")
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
        "aarch64-pmull" => Some(BackendOverride::Aarch64Pmull),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deterministic_bytes(len: usize) -> Vec<u8> {
        let mut value = 0x1234_5678u32;
        let mut bytes = Vec::with_capacity(len);

        for _ in 0..len {
            value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            bytes.push((value >> 24) as u8);
        }

        bytes
    }

    fn clmul64_reference(a: u64, b: u64) -> [u64; 2] {
        let mut product = 0u128;

        for bit in 0..64 {
            if (b >> bit) & 1 == 1 {
                product ^= (a as u128) << bit;
            }
        }

        [product as u64, (product >> 64) as u64]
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
        let mut bytes = vec![0xa5; 4112];
        let data = deterministic_bytes(4096);
        bytes[8..8 + data.len()].copy_from_slice(&data);

        for offset in 1..=7 {
            let slice = &bytes[offset..offset + 4096];
            assert_eq!(
                crc32c(slice),
                crc32c_scalar_reference(slice),
                "offset={offset}"
            );
        }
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
        assert_eq!(
            parse_backend_override("aarch64-pmull"),
            Some(BackendOverride::Aarch64Pmull)
        );
        assert_eq!(parse_backend_override("hardware"), None);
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
        assert_eq!(
            crc32c_with_backend(&data, Crc32cBackend::Aarch64Pmull),
            crc32c_scalar_reference(&data)
        );
    }

    #[test]
    fn pmull_probe_matches_scalar_clmul_reference() {
        if cfg!(target_arch = "aarch64") && aarch64_pmull_detected() {
            assert!(aarch64_pmull_compiled());
        }

        if !aarch64_pmull_runtime_available() {
            return;
        }

        let fixed_cases = [
            (0, 0),
            (0, 0x1234_5678_9abc_def0),
            (1, 0x1234_5678_9abc_def0),
            (0b11, 0b11),
            (u64::MAX, u64::MAX),
            (0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210),
        ];

        for (a, b) in fixed_cases {
            assert_eq!(
                pmull_clmul64(a, b),
                clmul64_reference(a, b),
                "a={a:#x} b={b:#x}"
            );
        }

        let mut a = 0x6a09_e667_f3bc_c909u64;
        let mut b = 0xbb67_ae85_84ca_a73bu64;

        for _ in 0..64 {
            a = a.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            b = b.wrapping_mul(1_442_695_040_888_963_407).wrapping_add(1);
            assert_eq!(
                pmull_clmul64(a, b),
                clmul64_reference(a, b),
                "a={a:#x} b={b:#x}"
            );
        }
    }
}
