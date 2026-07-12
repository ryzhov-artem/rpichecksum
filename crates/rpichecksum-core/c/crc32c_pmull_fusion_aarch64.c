/*
 * Fusion shape adapted from corsix/fast-crc32's generated
 * "neon crc32c v3s4x2e_v2" algorithm (MIT or zlib licensed).
 */
#include "rpichecksum_crc32c.h"

#if defined(__aarch64__) && defined(__ARM_FEATURE_AES) &&                         \
    defined(__ARM_FEATURE_CRC32)
#include <arm_acle.h>
#include <arm_neon.h>
#include <string.h>

static inline uint64_t load_u64(const uint8_t *data) {
    uint64_t value;
    memcpy(&value, data, sizeof(value));
    return value;
}

static inline uint64x2_t load_u64x2(const uint8_t *data) {
    return vreinterpretq_u64_u8(vld1q_u8(data));
}

static inline uint64x2_t clmul_low_xor(uint64x2_t accumulator,
                                       uint64x2_t constants,
                                       uint64x2_t addend) {
    uint64x2_t result;
    __asm__("pmull %0.1q, %2.1d, %3.1d\n"
            "eor %0.16b, %0.16b, %1.16b\n"
            : "=w"(result), "+w"(addend)
            : "w"(accumulator), "w"(constants));
    return result;
}

static inline uint64x2_t clmul_high_xor(uint64x2_t accumulator,
                                        uint64x2_t constants,
                                        uint64x2_t addend) {
    uint64x2_t result;
    __asm__("pmull2 %0.1q, %2.2d, %3.2d\n"
            "eor %0.16b, %0.16b, %1.16b\n"
            : "=w"(result), "+w"(addend)
            : "w"(accumulator), "w"(constants));
    return result;
}

static inline uint64x2_t fold_distance(uint64x2_t accumulator,
                                       uint64x2_t addend,
                                       uint64x2_t constants) {
    uint64x2_t low = clmul_low_xor(accumulator, constants, addend);
    return clmul_high_xor(accumulator, constants, low);
}

static inline uint64x2_t clmul_scalar(uint32_t a, uint32_t b) {
    uint64x2_t result;
    __asm__("pmull %0.1q, %1.1d, %2.1d\n"
            : "=w"(result)
            : "w"(vmovq_n_u64(a)), "w"(vmovq_n_u64(b)));
    return result;
}

static uint32_t x_pow_mod_reflected(uint64_t exponent) {
    uint64_t stack = ~(uint64_t)1;
    uint32_t accumulator;
    uint32_t low;

    for (; exponent > 191; exponent = (exponent >> 1) - 16) {
        stack = (stack << 1) + (exponent & 1);
    }
    stack = ~stack;
    accumulator = ((uint32_t)0x80000000) >> (exponent & 31);

    for (exponent >>= 5; exponent; exponent--) {
        accumulator = __crc32cw(accumulator, 0);
    }

    while ((low = stack & 1), stack >>= 1) {
        poly8x8_t value = vreinterpret_p8_u64(vmov_n_u64(accumulator));
        uint64_t square =
            vgetq_lane_u64(vreinterpretq_u64_p16(vmull_p8(value, value)), 0);
        accumulator = __crc32cd(0, square << low);
    }

    return accumulator;
}

static inline uint64x2_t crc_shift(uint32_t crc, size_t bytes) {
    return clmul_scalar(crc, x_pow_mod_reflected(bytes * 8 - 33));
}

static inline uint32_t crc_tail(uint32_t raw, const uint8_t *data, size_t len) {
    size_t offset = 0;

    while (len - offset >= 8) {
        raw = __crc32cd(raw, load_u64(data + offset));
        offset += 8;
    }

    while (offset < len) {
        raw = __crc32cb(raw, data[offset]);
        offset++;
    }

    return raw;
}

uint32_t rpichecksum_crc32c_pmull_fusion_v3s4_aarch64(
    uint32_t seed, const uint8_t *data, size_t len) {
    uint32_t raw = ~seed;

    if (len >= 112) {
        const uint8_t *end = data + len;
        size_t blocks = len / 112;
        size_t scalar_lane_len = blocks * 16;
        const uint8_t *vector_data = data + scalar_lane_len * 4;
        const uint8_t *scalar_limit = data + scalar_lane_len - 32;
        uint32_t crc1 = 0;
        uint32_t crc2 = 0;
        uint32_t crc3 = 0;
        uint64x2_t x0 = load_u64x2(vector_data);
        uint64x2_t x1 = load_u64x2(vector_data + 16);
        uint64x2_t x2 = load_u64x2(vector_data + 32);
        const uint64x2_t fold48 = {0x1c291d04ull, 0xddc0152bull};

        vector_data += 48;

        while (data <= scalar_limit) {
            x0 = fold_distance(x0, load_u64x2(vector_data), fold48);
            x1 = fold_distance(x1, load_u64x2(vector_data + 16), fold48);
            x2 = fold_distance(x2, load_u64x2(vector_data + 32), fold48);

            raw = __crc32cd(raw, load_u64(data));
            crc1 = __crc32cd(crc1, load_u64(data + scalar_lane_len));
            crc2 = __crc32cd(crc2, load_u64(data + scalar_lane_len * 2));
            crc3 = __crc32cd(crc3, load_u64(data + scalar_lane_len * 3));
            raw = __crc32cd(raw, load_u64(data + 8));
            crc1 = __crc32cd(crc1, load_u64(data + scalar_lane_len + 8));
            crc2 = __crc32cd(crc2, load_u64(data + scalar_lane_len * 2 + 8));
            crc3 = __crc32cd(crc3, load_u64(data + scalar_lane_len * 3 + 8));

            data += 16;
            vector_data += 48;
        }

        const uint64x2_t fold16 = {0xf20c0dfeull, 0x493c7d27ull};
        x0 = fold_distance(x0, x1, fold16);
        x0 = fold_distance(x0, x2, fold16);

        raw = __crc32cd(raw, load_u64(data));
        crc1 = __crc32cd(crc1, load_u64(data + scalar_lane_len));
        crc2 = __crc32cd(crc2, load_u64(data + scalar_lane_len * 2));
        crc3 = __crc32cd(crc3, load_u64(data + scalar_lane_len * 3));
        raw = __crc32cd(raw, load_u64(data + 8));
        crc1 = __crc32cd(crc1, load_u64(data + scalar_lane_len + 8));
        crc2 = __crc32cd(crc2, load_u64(data + scalar_lane_len * 2 + 8));
        crc3 = __crc32cd(crc3, load_u64(data + scalar_lane_len * 3 + 8));

        uint64x2_t shifted0 = crc_shift(raw, scalar_lane_len * 3 + blocks * 48);
        uint64x2_t shifted1 = crc_shift(crc1, scalar_lane_len * 2 + blocks * 48);
        uint64x2_t shifted2 = crc_shift(crc2, scalar_lane_len + blocks * 48);
        uint64x2_t shifted3 = crc_shift(crc3, blocks * 48);
        uint64_t shifted_crc = vgetq_lane_u64(
            veorq_u64(veorq_u64(shifted0, shifted1),
                      veorq_u64(shifted2, shifted3)),
            0);

        raw = __crc32cd(0, vgetq_lane_u64(x0, 0));
        raw = __crc32cd(raw, shifted_crc ^ vgetq_lane_u64(x0, 1));
        data = vector_data;
        len = (size_t)(end - data);
    }

    if (len >= 32) {
        uint64x2_t x0 = load_u64x2(data);
        uint64x2_t x1 = load_u64x2(data + 16);
        const uint64x2_t fold32 = {0x3da6d0cbull, 0xba4fc28eull};
        const uint64x2_t fold16 = {0xf20c0dfeull, 0x493c7d27ull};

        x0 = vsetq_lane_u64(vgetq_lane_u64(x0, 0) ^ raw, x0, 0);
        data += 32;
        len -= 32;

        while (len >= 32) {
            x0 = fold_distance(x0, load_u64x2(data), fold32);
            x1 = fold_distance(x1, load_u64x2(data + 16), fold32);
            data += 32;
            len -= 32;
        }

        x0 = fold_distance(x0, x1, fold16);
        raw = __crc32cd(0, vgetq_lane_u64(x0, 0));
        raw = __crc32cd(raw, vgetq_lane_u64(x0, 1));
    }

    raw = crc_tail(raw, data, len);
    return ~raw;
}
#else
#error "AArch64 PMULL fusion requires __aarch64__, __ARM_FEATURE_AES, and __ARM_FEATURE_CRC32"
#endif
