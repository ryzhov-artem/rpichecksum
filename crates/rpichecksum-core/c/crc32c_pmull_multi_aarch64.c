#include "rpichecksum_crc32c.h"

#if defined(__aarch64__) && defined(__ARM_FEATURE_AES) &&                         \
    defined(__ARM_FEATURE_CRC32)
#include <arm_acle.h>
#include <arm_neon.h>
#include <string.h>

#define RPICHECKSUM_MAX_FOLD_ACCUMULATORS 9

typedef struct {
    uint64_t physical_low;
    uint64_t physical_high;
} fold_constants_t;

static inline uint64x2_t load_u64x2(const uint8_t *data) {
    return vreinterpretq_u64_u8(vld1q_u8(data));
}

static inline uint64x2_t product_as_u64x2(poly128_t product) {
    uint64x2_t result;
    memcpy(&result, &product, sizeof(result));
    return result;
}

static inline uint64x2_t fold_distance(uint64x2_t accumulator,
                                       uint64x2_t addend,
                                       fold_constants_t constants) {
    const poly64x2_t constant_vector = {
        (poly64_t)constants.physical_low,
        (poly64_t)constants.physical_high,
    };
    const poly64x2_t accumulator_poly = vreinterpretq_p64_u64(accumulator);
    const poly128_t low_product =
        vmull_p64((poly64_t)vgetq_lane_u64(accumulator, 0),
                  (poly64_t)constants.physical_low);
    const poly128_t high_product =
        vmull_high_p64(accumulator_poly, constant_vector);

    return veorq_u64(
        addend,
        veorq_u64(product_as_u64x2(low_product),
                  product_as_u64x2(high_product)));
}

/* Values are derived and verified by the test-only natural-polynomial generator. */
static inline fold_constants_t folding_constants(size_t block_distance) {
    switch (block_distance) {
    case 1:
        return (fold_constants_t){0xf20c0dfeull, 0x493c7d27ull};
    case 2:
        return (fold_constants_t){0x3da6d0cbull, 0xba4fc28eull};
    case 4:
        return (fold_constants_t){0x740eef02ull, 0x9e4addf8ull};
    case 6:
        return (fold_constants_t){0xc49f4f67ull, 0x0715ce53ull};
    case 8:
        return (fold_constants_t){0x6992cea2ull, 0x0d3b6092ull};
    case 9:
        return (fold_constants_t){0x7e908048ull, 0xc96cfdc0ull};
    default:
        __builtin_unreachable();
    }
}

static inline uint32_t crc_tail(uint32_t raw, const uint8_t *data, size_t len) {
    size_t offset = 0;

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

    return raw;
}

static inline __attribute__((always_inline)) uint32_t
fold_multi(uint32_t seed, const uint8_t *data, size_t len, size_t lanes,
           fold_constants_t revisit_constants) {
    uint64x2_t accumulators[RPICHECKSUM_MAX_FOLD_ACCUMULATORS];
    size_t spans[RPICHECKSUM_MAX_FOLD_ACCUMULATORS];
    const size_t stride = lanes * 16;
    uint32_t raw = ~seed;
    size_t offset = 0;

    if (len < stride) {
        return ~crc_tail(raw, data, len);
    }

    for (size_t lane = 0; lane < lanes; lane++) {
        accumulators[lane] = load_u64x2(data + lane * 16);
        spans[lane] = 1;
    }
    accumulators[0] = vsetq_lane_u64(
        vgetq_lane_u64(accumulators[0], 0) ^ raw, accumulators[0], 0);
    offset = stride;

    while (len - offset >= stride * 2) {
        for (size_t lane = 0; lane < lanes; lane++) {
            accumulators[lane] =
                fold_distance(accumulators[lane],
                              load_u64x2(data + offset + lane * 16),
                              revisit_constants);
        }
        offset += stride;

        for (size_t lane = 0; lane < lanes; lane++) {
            accumulators[lane] =
                fold_distance(accumulators[lane],
                              load_u64x2(data + offset + lane * 16),
                              revisit_constants);
        }
        offset += stride;
    }

    if (len - offset >= stride) {
        for (size_t lane = 0; lane < lanes; lane++) {
            accumulators[lane] =
                fold_distance(accumulators[lane],
                              load_u64x2(data + offset + lane * 16),
                              revisit_constants);
        }
        offset += stride;
    }

    size_t group_count = lanes;
    while (group_count > 1) {
        size_t output = 0;
        size_t input = 0;

        while (input + 1 < group_count) {
            const size_t right_span = spans[input + 1];
            accumulators[output] =
                fold_distance(accumulators[input], accumulators[input + 1],
                              folding_constants(right_span));
            spans[output] = spans[input] + right_span;
            output++;
            input += 2;
        }

        if (input < group_count) {
            accumulators[output] = accumulators[input];
            spans[output] = spans[input];
            output++;
        }

        group_count = output;
    }

    raw = __crc32cd(0, vgetq_lane_u64(accumulators[0], 0));
    raw = __crc32cd(raw, vgetq_lane_u64(accumulators[0], 1));
    raw = crc_tail(raw, data + offset, len - offset);
    return ~raw;
}

uint32_t rpichecksum_crc32c_pmull_fold4_aarch64(uint32_t seed,
                                                const uint8_t *data,
                                                size_t len) {
    return fold_multi(seed, data, len, 4, folding_constants(4));
}

uint32_t rpichecksum_crc32c_pmull_fold6_aarch64(uint32_t seed,
                                                const uint8_t *data,
                                                size_t len) {
    return fold_multi(seed, data, len, 6, folding_constants(6));
}

uint32_t rpichecksum_crc32c_pmull_fold8_aarch64(uint32_t seed,
                                                const uint8_t *data,
                                                size_t len) {
    return fold_multi(seed, data, len, 8, folding_constants(8));
}

uint32_t rpichecksum_crc32c_pmull_fold9_aarch64(uint32_t seed,
                                                const uint8_t *data,
                                                size_t len) {
    return fold_multi(seed, data, len, 9, folding_constants(9));
}
#else
#error "AArch64 PMULL multi-fold requires __aarch64__, __ARM_FEATURE_AES, and __ARM_FEATURE_CRC32"
#endif
