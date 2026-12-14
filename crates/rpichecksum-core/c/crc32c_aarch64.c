#include "rpichecksum_crc32c.h"

#if defined(__aarch64__) && defined(__ARM_FEATURE_CRC32)
#include <arm_acle.h>
#include <string.h>

/*
 * ACLE's __crc32c* family implements CRC32C (the Castagnoli polynomial).
 * Keep this implementation in its own -march=armv8-a+crc compilation unit;
 * callers dispatch here only after the AArch64 runtime feature check passes.
 * memcpy keeps the multi-byte loads valid for unaligned input.
 */
uint32_t rpichecksum_crc32c_aarch64(uint32_t seed, const uint8_t *data,
                                    size_t len) {
    uint32_t crc = ~seed;
    size_t offset = 0;

    while (len - offset >= 8) {
        uint64_t value;
        memcpy(&value, data + offset, sizeof(value));
        crc = __crc32cd(crc, value);
        offset += 8;
    }

    if (len - offset >= 4) {
        uint32_t value;
        memcpy(&value, data + offset, sizeof(value));
        crc = __crc32cw(crc, value);
        offset += 4;
    }

    if (len - offset >= 2) {
        uint16_t value;
        memcpy(&value, data + offset, sizeof(value));
        crc = __crc32ch(crc, value);
        offset += 2;
    }

    if (len - offset >= 1) {
        crc = __crc32cb(crc, data[offset]);
    }

    return ~crc;
}
#else
#error "AArch64 CRC32 intrinsics require __aarch64__ and __ARM_FEATURE_CRC32"
#endif
