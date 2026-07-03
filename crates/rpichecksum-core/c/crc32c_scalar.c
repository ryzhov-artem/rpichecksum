#include "rpichecksum_crc32c.h"

#define CRC32C_POLY 0x82f63b78u

uint32_t rpichecksum_crc32c_scalar(uint32_t seed, const uint8_t *data,
                                   size_t len) {
    uint32_t crc = ~seed;

    for (size_t i = 0; i < len; i++) {
        crc ^= data[i];

        for (unsigned bit = 0; bit < 8; bit++) {
            uint32_t mask = 0u - (crc & 1u);
            crc = (crc >> 1) ^ (CRC32C_POLY & mask);
        }
    }

    return ~crc;
}
