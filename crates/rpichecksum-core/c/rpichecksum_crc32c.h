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

#if defined(__aarch64__) && defined(__ARM_FEATURE_AES)
void rpichecksum_pmull_clmul64(uint64_t a, uint64_t b, uint64_t out[2]);
#endif

#if defined(__aarch64__) && defined(__ARM_FEATURE_AES) &&                         \
    defined(__ARM_FEATURE_CRC32)
uint32_t rpichecksum_crc32c_pmull_fold1_aarch64(uint32_t seed,
                                                const uint8_t *data, size_t len);
#endif
#if defined(__aarch64__) && defined(__ARM_FEATURE_AES) &&                         \
    defined(__ARM_FEATURE_CRC32)
uint32_t rpichecksum_crc32c_pmull_fold4_aarch64(uint32_t seed,
                                                const uint8_t *data, size_t len);
uint32_t rpichecksum_crc32c_pmull_fold6_aarch64(uint32_t seed,
                                                const uint8_t *data, size_t len);
uint32_t rpichecksum_crc32c_pmull_fold8_aarch64(uint32_t seed,
                                                const uint8_t *data, size_t len);
uint32_t rpichecksum_crc32c_pmull_fold9_aarch64(uint32_t seed,
                                                const uint8_t *data, size_t len);
uint32_t rpichecksum_crc32c_pmull_fusion_v3s4_aarch64(
    uint32_t seed, const uint8_t *data, size_t len);
#endif

#endif
