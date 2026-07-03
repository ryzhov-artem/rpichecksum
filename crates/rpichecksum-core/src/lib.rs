#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crc32cBackend {
    Scalar,
    Aarch64Crc,
}

extern "C" {
    fn rpichecksum_crc32c_scalar(seed: u32, data: *const u8, len: usize) -> u32;
}

pub fn crc32c(bytes: &[u8]) -> u32 {
    crc32c_with_seed(0, bytes)
}

pub fn crc32c_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(seed, bytes)
}

pub fn crc32c_scalar_reference(bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(0, bytes)
}

pub fn crc32c_scalar_reference_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    unsafe { rpichecksum_crc32c_scalar(seed, bytes.as_ptr(), bytes.len()) }
}

pub fn backend() -> Crc32cBackend {
    Crc32cBackend::Scalar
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
