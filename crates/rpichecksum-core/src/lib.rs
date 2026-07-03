#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crc32cBackend {
    Scalar,
    Aarch64Crc,
}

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
    match backend() {
        Crc32cBackend::Scalar => crc32c_scalar_reference_with_seed(seed, bytes),
        Crc32cBackend::Aarch64Crc => crc32c_aarch64_with_seed(seed, bytes),
    }
}

pub fn crc32c_scalar_reference(bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(0, bytes)
}

pub fn crc32c_scalar_reference_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    unsafe { rpichecksum_crc32c_scalar(seed, bytes.as_ptr(), bytes.len()) }
}

pub fn backend() -> Crc32cBackend {
    if aarch64_crc_runtime_available() {
        return Crc32cBackend::Aarch64Crc;
    }

    Crc32cBackend::Scalar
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
}
