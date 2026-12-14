#ifndef RPICHECKSUM_CRC32C_H
#define RPICHECKSUM_CRC32C_H

#include <stddef.h>
#include <stdint.h>

uint32_t rpichecksum_crc32c_scalar(uint32_t seed, const uint8_t *data,
                                   size_t len);

#if defined(__aarch64__) && defined(__ARM_FEATURE_CRC32)
uint32_t rpichecksum_crc32c_aarch64(uint32_t seed, const uint8_t *data,
                                    size_t len);
#endif

#if defined(__x86_64__) && defined(__SSE4_2__)
uint32_t rpichecksum_crc32c_x86_sse42(uint32_t seed, const uint8_t *data,
                                      size_t len);
#endif

#endif
