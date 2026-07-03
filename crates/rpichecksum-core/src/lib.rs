#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crc32cBackend {
    Scalar,
    Aarch64Crc,
}

pub fn crc32c(bytes: &[u8]) -> u32 {
    crc32c_with_seed(0, bytes)
}

pub fn crc32c_with_seed(_seed: u32, _bytes: &[u8]) -> u32 {
    unimplemented!("CRC32C implementation will be added in the next milestone")
}

pub fn crc32c_scalar_reference(bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(0, bytes)
}

pub fn crc32c_scalar_reference_with_seed(_seed: u32, _bytes: &[u8]) -> u32 {
    unimplemented!("scalar CRC32C implementation will be added in the next milestone")
}

pub fn backend() -> Crc32cBackend {
    Crc32cBackend::Scalar
}
