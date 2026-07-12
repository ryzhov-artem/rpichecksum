#include "rpichecksum_crc32c.h"

#if defined(__aarch64__) && defined(__ARM_FEATURE_AES) &&                         \
    defined(__ARM_FEATURE_CRC32)
#include <arm_acle.h>
#include <arm_neon.h>
#include <string.h>

/* Derived and verified by the test-only natural-polynomial generator. */
#define CRC32C_FOLD16_LOW 0xf20c0dfeull
#define CRC32C_FOLD16_HIGH 0x493c7d27ull

static inline uint64x2_t load_u64x2(const uint8_t *data) {
    return vreinterpretq_u64_u8(vld1q_u8(data));
}

static inline uint64x2_t product_as_u64x2(poly128_t product) {
    uint64x2_t result;
    memcpy(&result, &product, sizeof(result));
    return result;
}

static inline uint64x2_t fold16(uint64x2_t accumulator,
                                uint64x2_t addend) {
    const poly64x2_t constants = {(poly64_t)CRC32C_FOLD16_LOW,
                                  (poly64_t)CRC32C_FOLD16_HIGH};
    poly64x2_t accumulator_poly = vreinterpretq_p64_u64(accumulator);
    poly128_t low_product =
        vmull_p64((poly64_t)vgetq_lane_u64(accumulator, 0),
                  (poly64_t)CRC32C_FOLD16_LOW);
    poly128_t high_product = vmull_high_p64(accumulator_poly, constants);

    return veorq_u64(
        addend,
        veorq_u64(product_as_u64x2(low_product),
                  product_as_u64x2(high_product)));
}

uint32_t rpichecksum_crc32c_pmull_fold1_aarch64(uint32_t seed,
                                                const uint8_t *data,
                                                size_t len) {
    uint32_t raw = ~seed;
    size_t offset = 0;

    if (len >= 16) {
        uint64x2_t accumulator = load_u64x2(data);
        accumulator =
            vsetq_lane_u64(vgetq_lane_u64(accumulator, 0) ^ raw, accumulator, 0);
        offset = 16;

        while (len - offset >= 16) {
            accumulator = fold16(accumulator, load_u64x2(data + offset));
            offset += 16;
        }

        raw = __crc32cd(0, vgetq_lane_u64(accumulator, 0));
        raw = __crc32cd(raw, vgetq_lane_u64(accumulator, 1));
    }

    while (len - offset >= 8) {
        uint64_t value;
        memcpy(&value, data + offset, sizeof(value));
        raw = __crc32cd(raw, value);
        offset += 8;
    }

    while (offset < len) {
        raw = __crc32cb(raw, data[offset]);
        offset++;
    }

    return ~raw;
}
#else
#error "AArch64 PMULL fold1 requires __aarch64__, __ARM_FEATURE_AES, and __ARM_FEATURE_CRC32"
#endif
