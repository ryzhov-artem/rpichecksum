#include "rpichecksum_crc32c.h"

#if defined(__aarch64__) && defined(__ARM_FEATURE_CRYPTO)
#include <arm_neon.h>
#include <string.h>

void rpichecksum_pmull_clmul64(uint64_t a, uint64_t b, uint64_t out[2]) {
    poly128_t product = vmull_p64((poly64_t)a, (poly64_t)b);
    memcpy(out, &product, sizeof(product));
}
#else
#error "AArch64 PMULL intrinsics require __aarch64__ and __ARM_FEATURE_CRYPTO"
#endif
