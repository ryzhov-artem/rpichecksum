#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crc32cBackend {
    Scalar,
    Aarch64Crc,
    Aarch64Pmull,
    Aarch64PmullFold,
    Aarch64PmullFusion,
}

impl Crc32cBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
            Self::Aarch64Pmull => "aarch64-pmull",
            Self::Aarch64PmullFold => "aarch64-pmull-fold",
            Self::Aarch64PmullFusion => "aarch64-pmull-fusion",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BackendOverride {
    Auto,
    Scalar,
    Aarch64Crc,
    Aarch64Pmull,
    Aarch64PmullFold,
    Aarch64PmullFusion,
}

impl BackendOverride {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Scalar => "scalar",
            Self::Aarch64Crc => "aarch64-crc",
            Self::Aarch64Pmull => "aarch64-pmull",
            Self::Aarch64PmullFold => "aarch64-pmull-fold",
            Self::Aarch64PmullFusion => "aarch64-pmull-fusion",
        }
    }
}

pub const BACKEND_ENV: &str = "RPICHECKSUM_BACKEND";

const CRC32C_REFLECTED_POLY: u32 = 0x82f6_3b78;
#[allow(dead_code)]
const CRC32C_REFLECTED_MODULUS: u64 = ((CRC32C_REFLECTED_POLY as u64) << 1) | 1;
const AARCH64_PMULL_CHUNKED_MIN_LEN: usize = 64 * 1024;
const AARCH64_PMULL_FUSION_MIN_LEN: usize = 16 * 1024;
const AARCH64_PMULL_FUSION_MAX_LEN: usize = 4 * 1024 * 1024;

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

#[cfg(rpichecksum_aarch64_pmull_fold1_c)]
extern "C" {
    fn rpichecksum_crc32c_pmull_fold1_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
}

#[cfg(rpichecksum_aarch64_pmull_multi_c)]
extern "C" {
    fn rpichecksum_crc32c_pmull_fold4_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
    fn rpichecksum_crc32c_pmull_fold6_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
    fn rpichecksum_crc32c_pmull_fold8_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
    fn rpichecksum_crc32c_pmull_fold9_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
}

#[cfg(rpichecksum_aarch64_pmull_fusion_c)]
extern "C" {
    fn rpichecksum_crc32c_pmull_fusion_v3s4_aarch64(seed: u32, data: *const u8, len: usize) -> u32;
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
            crc32c_aarch64_pmull_with_seed(seed, bytes)
        }
        Crc32cBackend::Aarch64Pmull => crc32c_best_non_pmull_with_seed(seed, bytes),
        Crc32cBackend::Aarch64PmullFold if aarch64_pmull_fold_runtime_available() => {
            crc32c_aarch64_pmull_fold_with_seed(seed, bytes)
        }
        Crc32cBackend::Aarch64PmullFold => crc32c_best_non_pmull_with_seed(seed, bytes),
        Crc32cBackend::Aarch64PmullFusion if aarch64_pmull_fusion_runtime_available() => {
            crc32c_aarch64_pmull_fusion_with_seed(seed, bytes)
        }
        Crc32cBackend::Aarch64PmullFusion => crc32c_best_non_pmull_with_seed(seed, bytes),
    }
}

pub fn crc32c_scalar_reference(bytes: &[u8]) -> u32 {
    crc32c_scalar_reference_with_seed(0, bytes)
}

pub fn crc32c_scalar_reference_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    unsafe { rpichecksum_crc32c_scalar(seed, bytes.as_ptr(), bytes.len()) }
}

pub fn crc32c_combine(crc_a: u32, crc_b: u32, len_b: u64) -> u32 {
    let advanced_a = crc32c_advance_zero_bytes_raw(!crc_a, len_b);
    let raw_b = !crc_b;
    let init_correction = crc32c_advance_zero_bytes_raw(u32::MAX, len_b);

    !(advanced_a ^ raw_b ^ init_correction)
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
        BackendOverride::Aarch64PmullFold => {
            if aarch64_pmull_fold_runtime_available() {
                Crc32cBackend::Aarch64PmullFold
            } else if aarch64_crc_runtime_available() {
                Crc32cBackend::Aarch64Crc
            } else {
                Crc32cBackend::Scalar
            }
        }
        BackendOverride::Aarch64PmullFusion => {
            if aarch64_pmull_fusion_runtime_available() {
                Crc32cBackend::Aarch64PmullFusion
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

fn crc32c_best_non_pmull_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    if aarch64_crc_runtime_available() {
        crc32c_aarch64_with_seed(seed, bytes)
    } else {
        crc32c_scalar_reference_with_seed(seed, bytes)
    }
}

fn crc32c_aarch64_pmull_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    if !aarch64_pmull_runtime_available() || bytes.len() < AARCH64_PMULL_CHUNKED_MIN_LEN {
        return crc32c_best_non_pmull_with_seed(seed, bytes);
    }

    crc32c_aarch64_pmull_chunked_with_seed(seed, bytes)
}

fn crc32c_aarch64_pmull_chunked_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    let quarter = bytes.len() / 4;
    let chunks = [
        &bytes[..quarter],
        &bytes[quarter..quarter * 2],
        &bytes[quarter * 2..quarter * 3],
        &bytes[quarter * 3..],
    ];

    let mut checksum = crc32c_best_non_pmull_with_seed(seed, chunks[0]);

    for chunk in &chunks[1..] {
        let chunk_crc = crc32c_best_non_pmull_with_seed(0, chunk);
        checksum = crc32c_combine_pmull_candidate(checksum, chunk_crc, chunk.len() as u64)
            .unwrap_or_else(|| crc32c_combine(checksum, chunk_crc, chunk.len() as u64));
    }

    checksum
}

fn crc32c_aarch64_pmull_fold_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    crc32c_pmull_multi_candidate(9, seed, bytes)
        .unwrap_or_else(|| crc32c_best_non_pmull_with_seed(seed, bytes))
}

fn crc32c_aarch64_pmull_fusion_with_seed(seed: u32, bytes: &[u8]) -> u32 {
    if (AARCH64_PMULL_FUSION_MIN_LEN..=AARCH64_PMULL_FUSION_MAX_LEN).contains(&bytes.len()) {
        crc32c_pmull_fusion_candidate(seed, bytes)
            .unwrap_or_else(|| crc32c_best_non_pmull_with_seed(seed, bytes))
    } else {
        crc32c_best_non_pmull_with_seed(seed, bytes)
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

pub fn aarch64_pmull_fold_runtime_available() -> bool {
    aarch64_pmull_fold_compiled() && aarch64_pmull_detected() && aarch64_crc_runtime_available()
}

pub fn aarch64_pmull_fold_compiled() -> bool {
    cfg!(rpichecksum_aarch64_pmull_multi_c)
}

pub fn aarch64_pmull_fusion_runtime_available() -> bool {
    aarch64_pmull_fusion_compiled() && aarch64_pmull_detected() && aarch64_crc_runtime_available()
}

pub fn aarch64_pmull_fusion_compiled() -> bool {
    cfg!(rpichecksum_aarch64_pmull_fusion_c)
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

#[allow(dead_code)]
#[cfg(rpichecksum_aarch64_pmull_fold1_c)]
fn crc32c_pmull_fold1_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
    if !aarch64_pmull_detected() || !aarch64_crc_detected() {
        return None;
    }

    Some(unsafe { rpichecksum_crc32c_pmull_fold1_aarch64(seed, bytes.as_ptr(), bytes.len()) })
}

#[allow(dead_code)]
#[cfg(not(rpichecksum_aarch64_pmull_fold1_c))]
fn crc32c_pmull_fold1_candidate(_seed: u32, _bytes: &[u8]) -> Option<u32> {
    None
}

#[allow(dead_code)]
#[cfg(rpichecksum_aarch64_pmull_multi_c)]
fn crc32c_pmull_multi_candidate(lanes: usize, seed: u32, bytes: &[u8]) -> Option<u32> {
    if !aarch64_pmull_detected() || !aarch64_crc_detected() {
        return None;
    }

    let function = match lanes {
        4 => rpichecksum_crc32c_pmull_fold4_aarch64,
        6 => rpichecksum_crc32c_pmull_fold6_aarch64,
        8 => rpichecksum_crc32c_pmull_fold8_aarch64,
        9 => rpichecksum_crc32c_pmull_fold9_aarch64,
        _ => return None,
    };

    Some(unsafe { function(seed, bytes.as_ptr(), bytes.len()) })
}

#[allow(dead_code)]
#[cfg(not(rpichecksum_aarch64_pmull_multi_c))]
fn crc32c_pmull_multi_candidate(_lanes: usize, _seed: u32, _bytes: &[u8]) -> Option<u32> {
    None
}

#[allow(dead_code)]
#[cfg(rpichecksum_aarch64_pmull_fusion_c)]
fn crc32c_pmull_fusion_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
    if !aarch64_pmull_detected() || !aarch64_crc_detected() {
        return None;
    }

    Some(unsafe { rpichecksum_crc32c_pmull_fusion_v3s4_aarch64(seed, bytes.as_ptr(), bytes.len()) })
}

#[allow(dead_code)]
#[cfg(not(rpichecksum_aarch64_pmull_fusion_c))]
fn crc32c_pmull_fusion_candidate(_seed: u32, _bytes: &[u8]) -> Option<u32> {
    None
}

fn crc32c_advance_zero_bytes_raw(mut raw_state: u32, mut len_bytes: u64) -> u32 {
    let mut operator = crc32c_zero_byte_operator();

    while len_bytes != 0 {
        if len_bytes & 1 != 0 {
            raw_state = gf2_matrix_times(&operator, raw_state);
        }

        len_bytes >>= 1;
        operator = gf2_matrix_square(&operator);
    }

    raw_state
}

fn crc32c_zero_byte_operator() -> [u32; 32] {
    let mut matrix = [0u32; 32];

    for bit in 0..32 {
        let mut value = 1u32 << bit;
        for _ in 0..8 {
            value = crc32c_advance_one_zero_bit_raw(value);
        }
        matrix[bit] = value;
    }

    matrix
}

fn crc32c_advance_one_zero_bit_raw(raw_state: u32) -> u32 {
    let shifted = raw_state >> 1;
    if raw_state & 1 == 0 {
        shifted
    } else {
        shifted ^ CRC32C_REFLECTED_POLY
    }
}

fn gf2_matrix_times(matrix: &[u32; 32], vector: u32) -> u32 {
    let mut result = 0;

    for (bit, column) in matrix.iter().enumerate() {
        if vector & (1u32 << bit) != 0 {
            result ^= column;
        }
    }

    result
}

fn gf2_matrix_square(matrix: &[u32; 32]) -> [u32; 32] {
    let mut square = [0u32; 32];

    for bit in 0..32 {
        square[bit] = gf2_matrix_times(matrix, matrix[bit]);
    }

    square
}

#[allow(dead_code)]
fn gf2_clmul_u32_reference(a: u32, b: u32) -> u64 {
    let mut product = 0u64;

    for bit in 0..32 {
        if (b >> bit) & 1 == 1 {
            product ^= (a as u64) << bit;
        }
    }

    product
}

#[allow(dead_code)]
fn gf2_reduce_crc32c_reflected(product: u64) -> u32 {
    let mut value = product;

    for bit in (32..64).rev() {
        if value & (1u64 << bit) != 0 {
            value ^= CRC32C_REFLECTED_MODULUS << (bit - 32);
        }
    }

    debug_assert_eq!(value >> 32, 0);
    value as u32
}

#[allow(dead_code)]
fn gf2_mul_mod_crc32c_reflected_reference(a: u32, b: u32) -> u32 {
    gf2_reduce_crc32c_reflected(gf2_clmul_u32_reference(a, b))
}

#[allow(dead_code)]
fn gf2_mul_mod_crc32c_reflected_pmull(a: u32, b: u32) -> Option<u32> {
    if !aarch64_pmull_compiled() || !aarch64_pmull_detected() {
        return None;
    }

    let [low, high] = pmull_clmul64(a as u64, b as u64);
    debug_assert_eq!(high, 0);
    Some(gf2_reduce_crc32c_reflected(low))
}

#[allow(dead_code)]
fn crc32c_advance_zero_bytes_raw_pmull_candidate(raw_state: u32, len_bytes: u64) -> Option<u32> {
    let factor = crc32c_advance_zero_bytes_raw(1, len_bytes);
    gf2_mul_mod_crc32c_reflected_pmull(raw_state, factor)
}

#[allow(dead_code)]
fn crc32c_combine_pmull_candidate(crc_a: u32, crc_b: u32, len_b: u64) -> Option<u32> {
    let advanced_a = crc32c_advance_zero_bytes_raw_pmull_candidate(!crc_a, len_b)?;
    let init_correction = crc32c_advance_zero_bytes_raw_pmull_candidate(u32::MAX, len_b)?;
    let raw_b = !crc_b;

    Some(!(advanced_a ^ raw_b ^ init_correction))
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
        "aarch64-pmull-fold" => Some(BackendOverride::Aarch64PmullFold),
        "aarch64-pmull-fusion" => Some(BackendOverride::Aarch64PmullFusion),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct Fold128 {
        /// The first eight bytes in stream order. In the reflected CRC
        /// representation these bits make the higher-degree contribution.
        physical_low: u64,
        /// The second eight bytes in stream order.
        physical_high: u64,
    }

    impl Fold128 {
        fn from_le_bytes(block: &[u8; 16]) -> Self {
            let mut low = [0u8; 8];
            let mut high = [0u8; 8];
            low.copy_from_slice(&block[..8]);
            high.copy_from_slice(&block[8..]);

            Self {
                physical_low: u64::from_le_bytes(low),
                physical_high: u64::from_le_bytes(high),
            }
        }

        fn to_le_bytes(self) -> [u8; 16] {
            let mut block = [0u8; 16];
            block[..8].copy_from_slice(&self.physical_low.to_le_bytes());
            block[8..].copy_from_slice(&self.physical_high.to_le_bytes());
            block
        }

        fn with_raw_state(mut self, raw_state: u32) -> Self {
            self.physical_low ^= u64::from(raw_state);
            self
        }

        fn basis(stream_bit: usize) -> Self {
            assert!(stream_bit < 128);

            if stream_bit < 64 {
                Self {
                    physical_low: 1u64 << stream_bit,
                    physical_high: 0,
                }
            } else {
                Self {
                    physical_low: 0,
                    physical_high: 1u64 << (stream_bit - 64),
                }
            }
        }
    }

    fn raw_crc_after(raw_state: u32, bytes: &[u8]) -> u32 {
        !crc32c_scalar_reference_with_seed(!raw_state, bytes)
    }

    fn advance_zero_bits_raw(mut raw_state: u32, bit_count: usize) -> u32 {
        for _ in 0..bit_count {
            raw_state = crc32c_advance_one_zero_bit_raw(raw_state);
        }

        raw_state
    }

    const CRC32C_NORMAL_MODULUS: u64 = 0x1_1edc_6f41;
    const FOLD_ACCUMULATOR_COUNTS: [usize; 6] = [1, 2, 4, 6, 8, 9];

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct FoldingConstants {
        distance_bytes: usize,
        physical_low_multiplier: u64,
        physical_high_multiplier: u64,
    }

    fn gf2_clmul_u32_normal(a: u32, b: u32) -> u64 {
        let mut product = 0u64;

        for bit in 0..32 {
            if b & (1u32 << bit) != 0 {
                product ^= u64::from(a) << bit;
            }
        }

        product
    }

    fn gf2_reduce_normal(mut polynomial: u128) -> u32 {
        while polynomial >> 32 != 0 {
            let degree = 127usize - polynomial.leading_zeros() as usize;
            polynomial ^= u128::from(CRC32C_NORMAL_MODULUS) << (degree - 32);
        }

        polynomial as u32
    }

    fn gf2_mul_mod_normal(a: u32, b: u32) -> u32 {
        gf2_reduce_normal(u128::from(gf2_clmul_u32_normal(a, b)))
    }

    fn x_pow_mod_normal(mut exponent: usize) -> u32 {
        let mut result = 1u32;
        let mut base = 2u32;

        while exponent != 0 {
            if exponent & 1 != 0 {
                result = gf2_mul_mod_normal(result, base);
            }

            exponent >>= 1;
            base = gf2_mul_mod_normal(base, base);
        }

        result
    }

    fn x_pow_mod_normal_slow(exponent: usize) -> u32 {
        let mut value = 1u64;

        for _ in 0..exponent {
            value <<= 1;
            if value & (1u64 << 32) != 0 {
                value ^= CRC32C_NORMAL_MODULUS;
            }
        }

        value as u32
    }

    fn generate_folding_constants(distance_bytes: usize) -> FoldingConstants {
        let distance_bits = distance_bytes
            .checked_mul(8)
            .expect("folding distance must fit usize");
        let high_exponent = distance_bits
            .checked_sub(33)
            .expect("folding distance must be at least five bytes");

        FoldingConstants {
            distance_bytes,
            physical_low_multiplier: u64::from(x_pow_mod_normal(distance_bits + 31).reverse_bits()),
            physical_high_multiplier: u64::from(x_pow_mod_normal(high_exponent).reverse_bits()),
        }
    }

    fn fold128_reference(
        accumulator: Fold128,
        addend: Fold128,
        constants: FoldingConstants,
    ) -> Fold128 {
        let [low_low, low_high] =
            clmul64_reference(accumulator.physical_low, constants.physical_low_multiplier);
        let [high_low, high_high] = clmul64_reference(
            accumulator.physical_high,
            constants.physical_high_multiplier,
        );

        Fold128 {
            physical_low: low_low ^ high_low ^ addend.physical_low,
            physical_high: low_high ^ high_high ^ addend.physical_high,
        }
    }

    fn scalar_stream_for_fold(first: Fold128, next: Fold128, distance_bytes: usize) -> Vec<u8> {
        assert!(distance_bytes >= 16);

        let mut stream = Vec::with_capacity(distance_bytes + 16);
        stream.extend_from_slice(&first.to_le_bytes());
        stream.resize(distance_bytes, 0);
        stream.extend_from_slice(&next.to_le_bytes());
        stream
    }
    type FoldingCandidate = fn(u32, &[u8]) -> Option<u32>;

    fn fold1_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
        crc32c_pmull_fold1_candidate(seed, bytes)
    }

    fn fold4_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
        crc32c_pmull_multi_candidate(4, seed, bytes)
    }

    fn fold6_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
        crc32c_pmull_multi_candidate(6, seed, bytes)
    }

    fn fold8_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
        crc32c_pmull_multi_candidate(8, seed, bytes)
    }

    fn fold9_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
        crc32c_pmull_multi_candidate(9, seed, bytes)
    }

    fn fusion_candidate(seed: u32, bytes: &[u8]) -> Option<u32> {
        crc32c_pmull_fusion_candidate(seed, bytes)
    }

    const FOLDING_CANDIDATES: [(&str, FoldingCandidate); 6] = [
        ("fold1", fold1_candidate),
        ("fold4", fold4_candidate),
        ("fold6", fold6_candidate),
        ("fold8", fold8_candidate),
        ("fold9", fold9_candidate),
        ("fusion-v3s4", fusion_candidate),
    ];

    fn pseudo_random_bytes(mut state: u64, len: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(len);

        for _ in 0..len {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            bytes.push((state >> 24) as u8);
        }

        bytes
    }

    fn assert_all_folding_candidates(seed: u32, bytes: &[u8], context: &str) {
        let expected = crc32c_scalar_reference_with_seed(seed, bytes);

        assert_eq!(
            crc32c_with_seed_and_backend(seed, bytes, Crc32cBackend::Aarch64Crc),
            expected,
            "aarch64-crc {context}"
        );
        assert_eq!(
            crc32c_with_seed_and_backend(seed, bytes, Crc32cBackend::Aarch64Pmull),
            expected,
            "chunked-pmull {context}"
        );

        for (name, candidate) in FOLDING_CANDIDATES {
            if let Some(actual) = candidate(seed, bytes) {
                assert_eq!(actual, expected, "{name} {context}");
            }
        }
    }
    type BenchmarkCandidate = fn(&[u8]) -> u32;

    fn benchmark_scalar(bytes: &[u8]) -> u32 {
        crc32c_scalar_reference(bytes)
    }

    fn benchmark_aarch64_crc(bytes: &[u8]) -> u32 {
        crc32c_aarch64_with_seed(0, bytes)
    }

    fn benchmark_chunked_pmull(bytes: &[u8]) -> u32 {
        crc32c_aarch64_pmull_with_seed(0, bytes)
    }

    fn benchmark_fold1(bytes: &[u8]) -> u32 {
        fold1_candidate(0, bytes).expect("fold1 candidate unavailable")
    }

    fn benchmark_fold4(bytes: &[u8]) -> u32 {
        fold4_candidate(0, bytes).expect("fold4 candidate unavailable")
    }

    fn benchmark_fold6(bytes: &[u8]) -> u32 {
        fold6_candidate(0, bytes).expect("fold6 candidate unavailable")
    }

    fn benchmark_fold8(bytes: &[u8]) -> u32 {
        fold8_candidate(0, bytes).expect("fold8 candidate unavailable")
    }

    fn benchmark_fold9(bytes: &[u8]) -> u32 {
        fold9_candidate(0, bytes).expect("fold9 candidate unavailable")
    }

    fn benchmark_fusion(bytes: &[u8]) -> u32 {
        fusion_candidate(0, bytes).expect("fusion candidate unavailable")
    }

    const BENCHMARK_CANDIDATES: [(&str, BenchmarkCandidate); 9] = [
        ("scalar", benchmark_scalar),
        ("aarch64-crc", benchmark_aarch64_crc),
        ("chunked-pmull", benchmark_chunked_pmull),
        ("fold1", benchmark_fold1),
        ("fold4x2", benchmark_fold4),
        ("fold6x2", benchmark_fold6),
        ("fold8x2", benchmark_fold8),
        ("fold9x2", benchmark_fold9),
        ("fusion-v3s4x2", benchmark_fusion),
    ];

    fn benchmark_round(
        candidate: BenchmarkCandidate,
        bytes: &[u8],
        iterations: u64,
    ) -> (std::time::Duration, u32) {
        let started = std::time::Instant::now();
        let mut checksum = 0u32;

        for _ in 0..iterations {
            checksum ^= std::hint::black_box(candidate(std::hint::black_box(bytes)));
        }

        (started.elapsed(), checksum)
    }

    fn calibrated_iterations(
        candidate: BenchmarkCandidate,
        bytes: &[u8],
        target: std::time::Duration,
    ) -> u64 {
        let calibration_target = std::time::Duration::from_millis(50);
        let mut iterations = 1u64;

        loop {
            let (elapsed, checksum) = benchmark_round(candidate, bytes, iterations);
            std::hint::black_box(checksum);

            if elapsed >= calibration_target || iterations >= (1u64 << 31) {
                let ratio = target.as_secs_f64() / elapsed.as_secs_f64().max(1e-9);
                return ((iterations as f64 * ratio).ceil() as u64).max(1);
            }

            iterations = iterations.saturating_mul(2);
        }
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

    fn clmul64_reference(a: u64, b: u64) -> [u64; 2] {
        let mut product = 0u128;

        for bit in 0..64 {
            if (b >> bit) & 1 == 1 {
                product ^= (a as u128) << bit;
            }
        }

        [product as u64, (product >> 64) as u64]
    }

    fn gf2_reduce_crc32c_reflected_long_division(product: u64) -> u32 {
        let mut coefficients = [false; 64];
        let mut modulus = [false; 33];

        for bit in 0..64 {
            coefficients[bit] = product & (1u64 << bit) != 0;
        }

        modulus[0] = true;
        for bit in 0..32 {
            modulus[bit + 1] = CRC32C_REFLECTED_POLY & (1u32 << bit) != 0;
        }

        for degree in (32..64).rev() {
            if coefficients[degree] {
                let shift = degree - 32;
                for bit in 0..=32 {
                    coefficients[shift + bit] ^= modulus[bit];
                }
            }
        }

        let mut remainder = 0u32;
        for bit in 0..32 {
            if coefficients[bit] {
                remainder |= 1u32 << bit;
            }
        }

        remainder
    }

    fn gf2_clmul_u32_pmull_for_test(a: u32, b: u32) -> Option<u64> {
        if !aarch64_pmull_compiled() || !aarch64_pmull_detected() {
            return None;
        }

        let [low, high] = pmull_clmul64(a as u64, b as u64);
        debug_assert_eq!(high, 0);
        Some(low)
    }

    fn assert_combine_matches_concat(a: &[u8], b: &[u8]) {
        let crc_a = crc32c(a);
        let crc_b = crc32c(b);
        let combined = crc32c_combine(crc_a, crc_b, b.len() as u64);
        let seeded = crc32c_with_seed(crc_a, b);

        let mut joined = Vec::with_capacity(a.len() + b.len());
        joined.extend_from_slice(a);
        joined.extend_from_slice(b);

        let expected = crc32c(&joined);
        assert_eq!(combined, expected, "a_len={} b_len={}", a.len(), b.len());
        assert_eq!(combined, seeded, "a_len={} b_len={}", a.len(), b.len());
    }

    fn assert_pmull_combine_candidate_matches(a: &[u8], b: &[u8]) {
        let crc_a = crc32c(a);
        let crc_b = crc32c(b);
        let candidate = crc32c_combine_pmull_candidate(crc_a, crc_b, b.len() as u64)
            .expect("PMULL candidate should be available");
        let reference = crc32c_combine(crc_a, crc_b, b.len() as u64);

        let mut joined = Vec::with_capacity(a.len() + b.len());
        joined.extend_from_slice(a);
        joined.extend_from_slice(b);

        let expected = crc32c(&joined);
        assert_eq!(candidate, reference, "a_len={} b_len={}", a.len(), b.len());
        assert_eq!(candidate, expected, "a_len={} b_len={}", a.len(), b.len());
    }

    #[test]
    fn fold128_maps_little_endian_blocks_to_physical_lanes() {
        let mut block = [0u8; 16];
        for (index, byte) in block.iter_mut().enumerate() {
            *byte = index as u8;
        }

        let fold = Fold128::from_le_bytes(&block);
        assert_eq!(fold.physical_low, 0x0706_0504_0302_0100);
        assert_eq!(fold.physical_high, 0x0f0e_0d0c_0b0a_0908);
        assert_eq!(fold.to_le_bytes(), block);

        // In the reflected representation the earlier stream bits are the
        // higher-degree polynomial contribution. They occupy physical_low.
        assert_eq!(Fold128::basis(0).physical_low, 1);
        assert_eq!(Fold128::basis(64).physical_high, 1);
    }

    #[test]
    fn fold128_raw_seed_injection_matches_scalar_crc() {
        let deterministic = deterministic_bytes(16);
        let mut deterministic_block = [0u8; 16];
        deterministic_block.copy_from_slice(&deterministic);
        let blocks = [[0u8; 16], [u8::MAX; 16], deterministic_block];
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];

        for seed in seeds {
            let raw_state = !seed;
            for block in blocks {
                let expected = raw_crc_after(raw_state, &block);
                let injected = Fold128::from_le_bytes(&block)
                    .with_raw_state(raw_state)
                    .to_le_bytes();
                let actual = raw_crc_after(0, &injected);
                assert_eq!(actual, expected, "seed={seed:#010x} block={block:02x?}");
            }
        }
    }

    #[test]
    fn fold128_basis_bits_match_reflected_crc_stream_order() {
        for stream_bit in 0..128 {
            let fold = Fold128::basis(stream_bit);
            let block = fold.to_le_bytes();

            if stream_bit < 64 {
                assert_eq!(fold.physical_low, 1u64 << stream_bit);
                assert_eq!(fold.physical_high, 0);
            } else {
                assert_eq!(fold.physical_low, 0);
                assert_eq!(fold.physical_high, 1u64 << (stream_bit - 64));
            }

            let actual = raw_crc_after(0, &block);
            let expected = advance_zero_bits_raw(1, 128 - stream_bit);
            assert_eq!(actual, expected, "stream_bit={stream_bit}");
        }
    }

    #[test]
    fn folding_constant_generator_matches_natural_polynomial_anchors() {
        let expected = [
            (1usize, 0xf20c_0dfeu64, 0x493c_7d27u64),
            (2, 0x3da6_d0cb, 0xba4f_c28e),
            (4, 0x740e_ef02, 0x9e4a_ddf8),
            (6, 0xc49f_4f67, 0x0715_ce53),
            (8, 0x6992_cea2, 0x0d3b_6092),
            (9, 0x7e90_8048, 0xc96c_fdc0),
        ];

        for (accumulators, expected_low, expected_high) in expected {
            let distance_bytes = accumulators * 16;
            let distance_bits = distance_bytes * 8;
            let constants = generate_folding_constants(distance_bytes);

            assert_eq!(constants.distance_bytes, distance_bytes);
            assert_eq!(
                x_pow_mod_normal(distance_bits + 31),
                x_pow_mod_normal_slow(distance_bits + 31)
            );
            assert_eq!(
                x_pow_mod_normal(distance_bits - 33),
                x_pow_mod_normal_slow(distance_bits - 33)
            );
            assert_eq!(
                constants.physical_low_multiplier, expected_low,
                "accumulators={accumulators}"
            );
            assert_eq!(
                constants.physical_high_multiplier, expected_high,
                "accumulators={accumulators}"
            );
        }
    }

    #[test]
    fn generated_folding_constants_match_scalar_crc_for_all_basis_blocks() {
        let zero = Fold128 {
            physical_low: 0,
            physical_high: 0,
        };

        for accumulators in FOLD_ACCUMULATOR_COUNTS {
            let distance_bytes = accumulators * 16;
            let constants = generate_folding_constants(distance_bytes);

            for stream_bit in 0..128 {
                let first = Fold128::basis(stream_bit);
                let folded = fold128_reference(first, zero, constants);
                let expected_stream = scalar_stream_for_fold(first, zero, distance_bytes);
                let actual = raw_crc_after(0, &folded.to_le_bytes());
                let expected = raw_crc_after(0, &expected_stream);

                assert_eq!(
                    actual, expected,
                    "accumulators={accumulators} stream_bit={stream_bit}"
                );
            }
        }
    }

    #[test]
    fn generated_folding_constants_match_scalar_crc_for_blocks() {
        let bytes = deterministic_bytes(32);
        let mut first_block = [0u8; 16];
        let mut next_block = [0u8; 16];
        first_block.copy_from_slice(&bytes[..16]);
        next_block.copy_from_slice(&bytes[16..]);

        let cases = [
            (
                Fold128::from_le_bytes(&first_block),
                Fold128::from_le_bytes(&next_block),
            ),
            (
                Fold128::from_le_bytes(&[u8::MAX; 16]),
                Fold128::from_le_bytes(&[0u8; 16]),
            ),
            (
                Fold128::from_le_bytes(&[0u8; 16]),
                Fold128::from_le_bytes(&[u8::MAX; 16]),
            ),
        ];

        for accumulators in FOLD_ACCUMULATOR_COUNTS {
            let distance_bytes = accumulators * 16;
            let constants = generate_folding_constants(distance_bytes);

            for (first, next) in cases {
                let folded = fold128_reference(first, next, constants);
                let expected_stream = scalar_stream_for_fold(first, next, distance_bytes);

                assert_eq!(
                    raw_crc_after(0, &folded.to_le_bytes()),
                    raw_crc_after(0, &expected_stream),
                    "accumulators={accumulators} first={first:?} next={next:?}"
                );
            }
        }
    }

    #[test]
    #[ignore = "development-time constant generator"]
    fn print_pmull_folding_constants() {
        for accumulators in FOLD_ACCUMULATOR_COUNTS {
            let constants = generate_folding_constants(accumulators * 16);
            println!(
                "accumulators={accumulators} distance={} low={:#010x} high={:#010x}",
                constants.distance_bytes,
                constants.physical_low_multiplier,
                constants.physical_high_multiplier
            );
        }
    }

    #[test]
    fn pmull_fold1_candidate_matches_scalar_for_lengths_and_seeds() {
        if !cfg!(rpichecksum_aarch64_pmull_fold1_c)
            || !aarch64_pmull_detected()
            || !aarch64_crc_detected()
        {
            assert_eq!(crc32c_pmull_fold1_candidate(0, b"candidate"), None);
            return;
        }

        let data = deterministic_bytes(4096);
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];

        for seed in seeds {
            for len in 0..=4096 {
                assert_eq!(
                    crc32c_pmull_fold1_candidate(seed, &data[..len]),
                    Some(crc32c_scalar_reference_with_seed(seed, &data[..len])),
                    "seed={seed:#010x} len={len}"
                );
            }
        }
    }

    #[test]
    fn pmull_fold1_candidate_matches_scalar_for_unaligned_slices() {
        if !cfg!(rpichecksum_aarch64_pmull_fold1_c)
            || !aarch64_pmull_detected()
            || !aarch64_crc_detected()
        {
            return;
        }

        let data = deterministic_bytes(4096 + 64);
        let lengths = [
            0usize, 1, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 255, 256, 257, 1023, 1024,
            1025, 4096,
        ];

        for offset in 0..=63 {
            for seed in [0, 0xdead_beef] {
                for len in lengths {
                    let slice = &data[offset..offset + len];
                    assert_eq!(
                        crc32c_pmull_fold1_candidate(seed, slice),
                        Some(crc32c_scalar_reference_with_seed(seed, slice)),
                        "offset={offset} seed={seed:#010x} len={len}"
                    );
                }
            }
        }
    }

    #[test]
    fn pmull_multi_candidates_match_scalar_for_lengths_and_seeds() {
        if !cfg!(rpichecksum_aarch64_pmull_multi_c)
            || !aarch64_pmull_detected()
            || !aarch64_crc_detected()
        {
            assert_eq!(crc32c_pmull_multi_candidate(4, 0, b"candidate"), None);
            return;
        }

        let data = deterministic_bytes(4096);
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];

        for lanes in [4usize, 6, 8, 9] {
            for len in 0..=4096 {
                assert_eq!(
                    crc32c_pmull_multi_candidate(lanes, 0, &data[..len]),
                    Some(crc32c_scalar_reference(&data[..len])),
                    "lanes={lanes} seed=0 len={len}"
                );
            }

            for seed in seeds {
                for len in [
                    0usize,
                    1,
                    7,
                    8,
                    15,
                    16,
                    lanes * 16 - 1,
                    lanes * 16,
                    lanes * 16 + 1,
                    lanes * 32 - 1,
                    lanes * 32,
                    lanes * 32 + 1,
                    1024,
                    4096,
                ] {
                    assert_eq!(
                        crc32c_pmull_multi_candidate(lanes, seed, &data[..len]),
                        Some(crc32c_scalar_reference_with_seed(seed, &data[..len])),
                        "lanes={lanes} seed={seed:#010x} len={len}"
                    );
                }
            }
        }

        assert_eq!(crc32c_pmull_multi_candidate(5, 0, &data), None);
    }

    #[test]
    fn pmull_multi_candidates_match_scalar_for_unaligned_slices() {
        if !cfg!(rpichecksum_aarch64_pmull_multi_c)
            || !aarch64_pmull_detected()
            || !aarch64_crc_detected()
        {
            return;
        }

        let data = deterministic_bytes(4096 + 64);

        for lanes in [4usize, 6, 8, 9] {
            let lengths = [
                lanes * 16 - 1,
                lanes * 16,
                lanes * 16 + 1,
                lanes * 32 - 1,
                lanes * 32,
                lanes * 32 + 1,
                1024,
                4096,
            ];

            for offset in 0..=63 {
                for len in lengths {
                    let slice = &data[offset..offset + len];
                    assert_eq!(
                        crc32c_pmull_multi_candidate(lanes, 0xdead_beef, slice),
                        Some(crc32c_scalar_reference_with_seed(0xdead_beef, slice)),
                        "lanes={lanes} offset={offset} len={len}"
                    );
                }
            }
        }
    }

    #[test]
    fn fusion_fold48_constants_match_generator() {
        let constants = generate_folding_constants(48);
        assert_eq!(constants.physical_low_multiplier, 0x1c29_1d04);
        assert_eq!(constants.physical_high_multiplier, 0xddc0_152b);
    }

    #[test]
    fn pmull_fusion_candidate_matches_scalar_for_lengths_and_seeds() {
        if !cfg!(rpichecksum_aarch64_pmull_fusion_c)
            || !aarch64_pmull_detected()
            || !aarch64_crc_detected()
        {
            assert_eq!(crc32c_pmull_fusion_candidate(0, b"candidate"), None);
            return;
        }

        let data = deterministic_bytes(4096);
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];

        for seed in seeds {
            for len in 0..=4096 {
                assert_eq!(
                    crc32c_pmull_fusion_candidate(seed, &data[..len]),
                    Some(crc32c_scalar_reference_with_seed(seed, &data[..len])),
                    "seed={seed:#010x} len={len}"
                );
            }
        }
    }

    #[test]
    fn pmull_fusion_candidate_matches_scalar_for_unaligned_slices() {
        if !cfg!(rpichecksum_aarch64_pmull_fusion_c)
            || !aarch64_pmull_detected()
            || !aarch64_crc_detected()
        {
            return;
        }

        let data = deterministic_bytes(4096 + 64);
        let lengths = [
            0usize, 1, 7, 8, 15, 16, 31, 32, 33, 63, 64, 111, 112, 113, 223, 224, 225, 1023, 1024,
            1025, 4096,
        ];

        for offset in 0..=63 {
            for seed in [0, 0xdead_beef] {
                for len in lengths {
                    let slice = &data[offset..offset + len];
                    assert_eq!(
                        crc32c_pmull_fusion_candidate(seed, slice),
                        Some(crc32c_scalar_reference_with_seed(seed, slice)),
                        "offset={offset} seed={seed:#010x} len={len}"
                    );
                }
            }
        }
    }

    #[test]
    fn folding_candidates_match_reproducible_random_buffers() {
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];
        let mut state = 0x6a09_e667_f3bc_c909u64;

        for case in 0..128 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;

            let len = (state as usize) % 65_537;
            let offset = ((state >> 32) as usize) & 63;
            let data = pseudo_random_bytes(state ^ case as u64, len + offset);
            let slice = &data[offset..];
            let seed = seeds[case % seeds.len()];

            assert_all_folding_candidates(
                seed,
                slice,
                &format!("random case={case} offset={offset} len={len}"),
            );
        }
    }

    #[test]
    fn folding_candidates_support_incremental_splits() {
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];

        for len in [
            0usize, 1, 7, 8, 15, 16, 17, 31, 32, 63, 64, 111, 112, 113, 255, 256, 1023, 1024, 4096,
            65_536,
        ] {
            let data = pseudo_random_bytes(0x510e_527f_ade6_82d1 ^ len as u64, len);
            let splits = [
                0,
                len.min(1),
                len / 7,
                len / 3,
                len / 2,
                (len * 2) / 3,
                len.saturating_sub(1),
                len,
            ];

            for seed in seeds {
                for (name, candidate) in FOLDING_CANDIDATES {
                    let Some(full) = candidate(seed, &data) else {
                        continue;
                    };

                    for split in splits {
                        let left = candidate(seed, &data[..split])
                            .expect("candidate availability changed within one test");
                        let incremental = candidate(left, &data[split..])
                            .expect("candidate availability changed within one test");
                        assert_eq!(
                            incremental, full,
                            "{name} seed={seed:#010x} len={len} split={split}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn all_candidates_match_known_crc32c_vector() {
        assert_all_folding_candidates(0, b"123456789", "known vector");
        for (name, candidate) in FOLDING_CANDIDATES {
            if let Some(checksum) = candidate(0, b"123456789") {
                assert_eq!(checksum, 0xe306_9283, "{name}");
            }
        }
    }
    #[test]
    #[ignore = "hardware benchmark; run through scripts/bench-pmull-candidates.sh"]
    fn pmull_folding_benchmark_matrix() {
        if !aarch64_pmull_detected()
            || !aarch64_crc_detected()
            || !cfg!(rpichecksum_aarch64_pmull_fusion_c)
            || !cfg!(rpichecksum_aarch64_pmull_multi_c)
            || !cfg!(rpichecksum_aarch64_pmull_fold1_c)
        {
            eprintln!("PMULL/CRC folding candidates are unavailable on this host");
            return;
        }

        let target_ms = std::env::var("RPICHECKSUM_BENCH_TARGET_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(300)
            .clamp(250, 500);
        let rounds = std::env::var("RPICHECKSUM_BENCH_ROUNDS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(5)
            .max(3);
        let target = std::time::Duration::from_millis(target_ms);
        let sizes = [
            256usize,
            1024,
            4096,
            16 * 1024,
            64 * 1024,
            256 * 1024,
            1024 * 1024,
            4 * 1024 * 1024,
            16 * 1024 * 1024,
            32 * 1024 * 1024,
        ];

        println!("benchmark target_ms={target_ms} rounds={rounds}");

        for size in sizes {
            let data = pseudo_random_bytes(0x1f83_d9ab_fb41_bd6b ^ size as u64, size);
            let expected = crc32c_scalar_reference(&data);
            println!("size={size}");

            for (name, candidate) in BENCHMARK_CANDIDATES {
                assert_eq!(candidate(&data), expected, "{name} size={size}");

                // Calibration also serves as a warm-up and is excluded from results.
                let iterations = calibrated_iterations(candidate, &data, target);
                let mut throughputs = Vec::with_capacity(rounds);
                let mut checksum_guard = 0u32;

                for _ in 0..rounds {
                    let (elapsed, checksum) = benchmark_round(candidate, &data, iterations);
                    checksum_guard ^= checksum;
                    let mebibytes = size as f64 * iterations as f64 / (1024.0 * 1024.0);
                    throughputs.push(mebibytes / elapsed.as_secs_f64());
                }

                std::hint::black_box(checksum_guard);
                throughputs.sort_by(|left, right| left.total_cmp(right));
                let minimum = throughputs[0];
                let median = throughputs[throughputs.len() / 2];
                let best = throughputs[throughputs.len() - 1];

                println!(
                    "result size={size} case={name} iterations={iterations} \
                     checksum={expected:08x} median_mib_s={median:.3} \
                     min_mib_s={minimum:.3} best_mib_s={best:.3}"
                );
            }
        }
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
    fn combine_fixed_cases_match_concat_crc() {
        assert_combine_matches_concat(b"", b"");
        assert_combine_matches_concat(b"non-empty", b"");
        assert_combine_matches_concat(b"", b"123456789");
        assert_combine_matches_concat(b"hello ", b"rustdb");
        assert_combine_matches_concat(b"1234", b"56789");

        assert_eq!(
            crc32c_combine(crc32c(b"1234"), crc32c(b"56789"), 5),
            0xe306_9283
        );
    }

    #[test]
    fn combine_deterministic_splits_match_concat_and_seeded_crc() {
        for len in 0..=128 {
            let data = deterministic_bytes(len);
            for split in 0..=len {
                assert_combine_matches_concat(&data[..split], &data[split..]);
            }
        }

        for len in [
            255usize, 256, 257, 511, 512, 513, 1023, 1024, 1025, 2047, 2048, 4096,
        ] {
            let data = deterministic_bytes(len);
            let split_points = [
                0,
                1,
                len / 7,
                len / 3,
                len / 2,
                (len * 2) / 3,
                len.saturating_sub(1),
                len,
            ];

            for split in split_points {
                assert_combine_matches_concat(&data[..split], &data[split..]);
            }
        }
    }

    #[test]
    fn combine_supports_nonzero_initial_seed() {
        let seeds = [1, 0x1234_abcd, 0x8000_0000, u32::MAX];

        for seed in seeds {
            for len in [0usize, 1, 2, 3, 7, 16, 31, 64, 127, 255, 1024] {
                let data = deterministic_bytes(len);
                for split in [0, len / 3, len / 2, len.saturating_sub(1), len] {
                    let a = &data[..split];
                    let b = &data[split..];

                    let mut joined = Vec::with_capacity(data.len());
                    joined.extend_from_slice(a);
                    joined.extend_from_slice(b);

                    let combined =
                        crc32c_combine(crc32c_with_seed(seed, a), crc32c(b), b.len() as u64);
                    let expected = crc32c_with_seed(seed, &joined);
                    assert_eq!(
                        combined, expected,
                        "seed={seed:#010x} len={len} split={split}"
                    );
                }
            }
        }
    }

    #[test]
    fn zero_byte_raw_advancement_matches_scalar_crc() {
        let zeros = vec![0u8; 64];
        let raw_states = [0, 1, u32::MAX, 0x1234_abcd, 0x82f6_3b78, 0xdead_beef];

        for raw in raw_states {
            for len in 0..=zeros.len() {
                let published = crc32c_scalar_reference_with_seed(!raw, &zeros[..len]);
                let expected_raw = !published;
                assert_eq!(
                    crc32c_advance_zero_bytes_raw(raw, len as u64),
                    expected_raw,
                    "raw={raw:#010x} len={len}"
                );
            }
        }
    }

    #[test]
    fn gf2_clmul_u32_reference_matches_known_values() {
        let cases = [
            (0, 0, 0),
            (0, 0x1234_5678, 0),
            (1, 0x1234_5678, 0x1234_5678),
            (0b11, 0b11, 0b101),
            (0x8000_0000, 0x2, 0x1_0000_0000),
        ];

        for (a, b, expected) in cases {
            assert_eq!(gf2_clmul_u32_reference(a, b), expected, "a={a:#x} b={b:#x}");
        }
    }

    #[test]
    fn gf2_clmul_u32_pmull_matches_scalar_reference() {
        if cfg!(target_arch = "aarch64") && aarch64_pmull_detected() {
            assert!(aarch64_pmull_compiled());
        }

        let fixed_cases = [
            (0, 0),
            (0, 0x1234_5678),
            (1, 0x1234_5678),
            (0b11, 0b11),
            (u32::MAX, u32::MAX),
            (0x0123_4567, 0x89ab_cdef),
            (CRC32C_REFLECTED_POLY, 0x0101_0101),
        ];

        for (a, b) in fixed_cases {
            let Some(pmull_product) = gf2_clmul_u32_pmull_for_test(a, b) else {
                return;
            };
            assert_eq!(
                pmull_product,
                gf2_clmul_u32_reference(a, b),
                "a={a:#x} b={b:#x}"
            );
        }

        let mut a = 0x9e37_79b9u32;
        let mut b = 0x7f4a_7c15u32;

        for _ in 0..512 {
            a = a.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            b = b.rotate_left(5) ^ a.wrapping_mul(22_695_477).wrapping_add(1);

            let Some(pmull_product) = gf2_clmul_u32_pmull_for_test(a, b) else {
                return;
            };
            assert_eq!(
                pmull_product,
                gf2_clmul_u32_reference(a, b),
                "a={a:#x} b={b:#x}"
            );
        }
    }

    #[test]
    fn gf2_reduce_crc32c_reflected_reference_matches_known_products() {
        assert_eq!(gf2_reduce_crc32c_reflected(0), 0);
        assert_eq!(gf2_reduce_crc32c_reflected(1), 1);
        assert_eq!(gf2_reduce_crc32c_reflected(1u64 << 31), 1u32 << 31);
        assert_eq!(
            gf2_reduce_crc32c_reflected(1u64 << 32),
            CRC32C_REFLECTED_MODULUS as u32
        );
        assert_eq!(gf2_reduce_crc32c_reflected(CRC32C_REFLECTED_MODULUS), 0);
        assert_eq!(
            gf2_reduce_crc32c_reflected(CRC32C_REFLECTED_MODULUS ^ 0xa5a5_5a5a),
            0xa5a5_5a5a
        );
    }

    #[test]
    fn gf2_mul_mod_crc32c_reflected_matches_independent_long_division() {
        let fixed_cases = [
            (0, 0),
            (0, 0x1234_5678),
            (1, 0x1234_5678),
            (0b11, 0b11),
            (u32::MAX, u32::MAX),
            (0x0123_4567, 0x89ab_cdef),
            (CRC32C_REFLECTED_POLY, 0x0101_0101),
        ];

        for (a, b) in fixed_cases {
            let product = gf2_clmul_u32_reference(a, b);
            assert_eq!(
                gf2_mul_mod_crc32c_reflected_reference(a, b),
                gf2_reduce_crc32c_reflected_long_division(product),
                "a={a:#x} b={b:#x}"
            );
        }

        let mut a = 0x243f_6a88u32;
        let mut b = 0x85a3_08d3u32;

        for _ in 0..1024 {
            a = a.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            b = b.rotate_right(3) ^ a.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);

            let product = gf2_clmul_u32_reference(a, b);
            assert_eq!(
                gf2_mul_mod_crc32c_reflected_reference(a, b),
                gf2_reduce_crc32c_reflected_long_division(product),
                "a={a:#x} b={b:#x}"
            );
        }
    }

    #[test]
    fn reflected_mul_mod_factor_matches_zero_byte_advancement() {
        let states = [
            0,
            1,
            u32::MAX,
            0x1234_abcd,
            0x82f6_3b78,
            0xdead_beef,
            0x0bad_f00d,
        ];
        let lengths = [0, 1, 2, 3, 4, 5, 7, 8, 16, 31, 32, 63, 64, 127, 255, 1024];

        for len in lengths {
            let factor = crc32c_advance_zero_bytes_raw(1, len);
            for state in states {
                assert_eq!(
                    gf2_mul_mod_crc32c_reflected_reference(state, factor),
                    crc32c_advance_zero_bytes_raw(state, len),
                    "state={state:#010x} len={len} factor={factor:#010x}"
                );
            }
        }
    }

    #[test]
    fn gf2_mul_mod_crc32c_reflected_pmull_matches_reference_fixed_values() {
        if !aarch64_pmull_runtime_available() {
            assert_eq!(gf2_mul_mod_crc32c_reflected_pmull(1, 1), None);
            return;
        }

        let cases = [
            (0, 0),
            (0, 0x1234_5678),
            (1, 0x1234_5678),
            (0b11, 0b11),
            (u32::MAX, u32::MAX),
            (0x0123_4567, 0x89ab_cdef),
            (CRC32C_REFLECTED_POLY, 0x0101_0101),
        ];

        for (a, b) in cases {
            assert_eq!(
                gf2_mul_mod_crc32c_reflected_pmull(a, b),
                Some(gf2_mul_mod_crc32c_reflected_reference(a, b)),
                "a={a:#010x} b={b:#010x}"
            );
        }
    }

    #[test]
    fn gf2_mul_mod_crc32c_reflected_pmull_matches_reference_deterministic_values() {
        if !aarch64_pmull_runtime_available() {
            assert_eq!(gf2_mul_mod_crc32c_reflected_pmull(1, 1), None);
            return;
        }

        let mut a = 0x517c_c1b7u32;
        let mut b = 0x2722_0a95u32;

        for _ in 0..1024 {
            a = a.rotate_left(7).wrapping_mul(1_664_525).wrapping_add(1);
            b = b.rotate_right(11) ^ a.wrapping_mul(22_695_477).wrapping_add(0x9e37_79b9);

            assert_eq!(
                gf2_mul_mod_crc32c_reflected_pmull(a, b),
                Some(gf2_mul_mod_crc32c_reflected_reference(a, b)),
                "a={a:#010x} b={b:#010x}"
            );
        }
    }

    #[test]
    fn pmull_zero_byte_advancement_candidate_matches_reference() {
        if !aarch64_pmull_runtime_available() {
            assert_eq!(crc32c_advance_zero_bytes_raw_pmull_candidate(1, 1), None);
            return;
        }

        let states = [0, 1, u32::MAX, 0x1234_abcd, 0xdead_beef, 0x82f6_3b78];
        let lengths = [
            0, 1, 2, 3, 4, 5, 7, 8, 16, 31, 32, 63, 64, 127, 255, 1024, 4096,
        ];

        for state in states {
            for len in lengths {
                assert_eq!(
                    crc32c_advance_zero_bytes_raw_pmull_candidate(state, len),
                    Some(crc32c_advance_zero_bytes_raw(state, len)),
                    "state={state:#010x} len={len}"
                );
            }
        }
    }

    #[test]
    fn pmull_combine_candidate_matches_reference_fixed_cases() {
        if !aarch64_pmull_runtime_available() {
            assert_eq!(crc32c_combine_pmull_candidate(0, 0, 0), None);
            return;
        }

        assert_pmull_combine_candidate_matches(b"", b"");
        assert_pmull_combine_candidate_matches(b"non-empty", b"");
        assert_pmull_combine_candidate_matches(b"", b"123456789");
        assert_pmull_combine_candidate_matches(b"hello ", b"rustdb");
        assert_pmull_combine_candidate_matches(b"1234", b"56789");
    }

    #[test]
    fn pmull_combine_candidate_matches_reference_deterministic_splits() {
        if !aarch64_pmull_runtime_available() {
            assert_eq!(crc32c_combine_pmull_candidate(0, 0, 0), None);
            return;
        }

        for len in 0..=128 {
            let data = deterministic_bytes(len);
            for split in 0..=len {
                assert_pmull_combine_candidate_matches(&data[..split], &data[split..]);
            }
        }

        for len in [
            255usize, 256, 257, 511, 512, 513, 1023, 1024, 1025, 2047, 2048, 4096,
        ] {
            let data = deterministic_bytes(len);
            let split_points = [
                0,
                1,
                len / 7,
                len / 3,
                len / 2,
                (len * 2) / 3,
                len.saturating_sub(1),
                len,
            ];

            for split in split_points {
                assert_pmull_combine_candidate_matches(&data[..split], &data[split..]);
            }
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
        assert_eq!(
            parse_backend_override("aarch64-pmull-fold"),
            Some(BackendOverride::Aarch64PmullFold)
        );
        assert_eq!(
            parse_backend_override("aarch64-pmull-fusion"),
            Some(BackendOverride::Aarch64PmullFusion)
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
        assert_eq!(
            crc32c_with_backend(&data, Crc32cBackend::Aarch64PmullFold),
            crc32c_scalar_reference(&data)
        );
        assert_eq!(
            crc32c_with_backend(&data, Crc32cBackend::Aarch64PmullFusion),
            crc32c_scalar_reference(&data)
        );
    }

    #[test]
    fn explicit_pmull_fold_backend_matches_scalar_reference() {
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];
        let sizes = [0usize, 1, 15, 16, 17, 255, 256, 4096, 65_536, 1_048_576];

        for size in sizes {
            let data = deterministic_bytes(size);
            for seed in seeds {
                assert_eq!(
                    crc32c_with_seed_and_backend(seed, &data, Crc32cBackend::Aarch64PmullFold),
                    crc32c_scalar_reference_with_seed(seed, &data),
                    "seed={seed:#010x} size={size}"
                );
            }
        }

        let padded = deterministic_bytes(65_536 + 64);
        for offset in 1..=63 {
            let slice = &padded[offset..offset + 65_536];
            assert_eq!(
                crc32c_with_backend(slice, Crc32cBackend::Aarch64PmullFold),
                crc32c_scalar_reference(slice),
                "offset={offset}"
            );
        }

        assert_ne!(detected_backend(), Crc32cBackend::Aarch64PmullFold);
    }

    #[test]
    fn explicit_pmull_fusion_backend_matches_scalar_at_policy_boundaries() {
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];
        let sizes = [
            AARCH64_PMULL_FUSION_MIN_LEN - 1,
            AARCH64_PMULL_FUSION_MIN_LEN,
            AARCH64_PMULL_FUSION_MIN_LEN + 1,
            AARCH64_PMULL_FUSION_MAX_LEN - 1,
            AARCH64_PMULL_FUSION_MAX_LEN,
            AARCH64_PMULL_FUSION_MAX_LEN + 1,
        ];

        for size in sizes {
            let data = deterministic_bytes(size);
            for seed in seeds {
                assert_eq!(
                    crc32c_with_seed_and_backend(seed, &data, Crc32cBackend::Aarch64PmullFusion,),
                    crc32c_scalar_reference_with_seed(seed, &data),
                    "seed={seed:#010x} size={size}"
                );
            }
        }

        let padded = deterministic_bytes(AARCH64_PMULL_FUSION_MIN_LEN + 64);
        for offset in 0..=63 {
            let slice = &padded[offset..offset + AARCH64_PMULL_FUSION_MIN_LEN];
            assert_eq!(
                crc32c_with_backend(slice, Crc32cBackend::Aarch64PmullFusion),
                crc32c_scalar_reference(slice),
                "offset={offset}"
            );
        }

        assert_ne!(detected_backend(), Crc32cBackend::Aarch64PmullFusion);
    }

    #[test]
    fn explicit_aarch64_pmull_backend_matches_scalar_for_selected_sizes() {
        let sizes = [
            0usize, 1, 7, 8, 31, 64, 1024, 65_535, 65_536, 65_537, 262_144, 1_048_576,
        ];

        for size in sizes {
            let data = deterministic_bytes(size);
            assert_eq!(
                crc32c_with_backend(&data, Crc32cBackend::Aarch64Pmull),
                crc32c_scalar_reference(&data),
                "size={size}"
            );
        }
    }

    #[test]
    fn explicit_aarch64_pmull_backend_matches_scalar_for_seeded_inputs() {
        let seeds = [0, 1, 0x1234_abcd, 0xdead_beef, u32::MAX];
        let sizes = [
            0usize, 1, 7, 8, 31, 64, 1024, 65_535, 65_536, 65_537, 262_144, 1_048_576,
        ];

        for size in sizes {
            let data = deterministic_bytes(size);
            for seed in seeds {
                assert_eq!(
                    crc32c_with_seed_and_backend(seed, &data, Crc32cBackend::Aarch64Pmull),
                    crc32c_scalar_reference_with_seed(seed, &data),
                    "seed={seed:#010x} size={size}"
                );
            }
        }
    }

    #[test]
    fn explicit_aarch64_pmull_backend_matches_scalar_for_unaligned_slices() {
        let data = deterministic_bytes(AARCH64_PMULL_CHUNKED_MIN_LEN + 1);
        let mut bytes = vec![0xa5; data.len() + 16];
        bytes[8..8 + data.len()].copy_from_slice(&data);

        for offset in 1..=7 {
            let slice = &bytes[offset..offset + data.len()];
            assert_eq!(
                crc32c_with_backend(slice, Crc32cBackend::Aarch64Pmull),
                crc32c_scalar_reference(slice),
                "offset={offset}"
            );
        }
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
