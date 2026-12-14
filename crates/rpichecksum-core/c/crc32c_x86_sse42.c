#include "rpichecksum_crc32c.h"

#if defined(__x86_64__) && defined(__SSE4_2__)
#include <nmmintrin.h>
#include <string.h>

/*
 * The SSE4.2 CRC32 instruction implements CRC32C (the Castagnoli
 * polynomial). Keep this implementation in its own -msse4.2 compilation unit;
 * callers dispatch here only after the runtime sse4.2 feature check passes.
 * memcpy keeps the multi-byte loads valid for unaligned input.
 */
uint32_t rpichecksum_crc32c_x86_sse42(uint32_t seed, const uint8_t *data,
                                      size_t len) {
    uint64_t crc = (uint32_t)~seed;
    size_t offset = 0;

    while (len - offset >= 8) {
        uint64_t value;
        memcpy(&value, data + offset, sizeof(value));
        crc = _mm_crc32_u64(crc, value);
        offset += 8;
    }

    uint32_t crc32 = (uint32_t)crc;
    while (offset < len) {
        crc32 = _mm_crc32_u8(crc32, data[offset]);
        offset += 1;
    }

    return ~crc32;
}
#else
#error "x86_64 CRC32C intrinsics require __x86_64__ and __SSE4_2__"
#endif
