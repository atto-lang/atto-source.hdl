/* Host reference only, not extracted from Atto or RTL. */
#include <stdint.h>
#include <inttypes.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
static int16_t reference(int64_t s) {
    int64_t q = s / INT64_C(32768);
    if (q < INT16_MIN) return INT16_MIN;
    if (q > INT16_MAX) return INT16_MAX;
    return (int16_t)q;
}
static int16_t candidate(int64_t s) {
    if (s <= -INT64_C(1073741824)) return INT16_MIN;
    if (s >= INT64_C(1073741824)) return INT16_MAX;
    uint64_t magnitude = (uint64_t)(s < 0 ? -s : s);
    int64_t q = (int64_t)(magnitude >> 15);
    return (int16_t)(s < 0 ? -q : q);
}
static uint64_t checks;
static void check(int64_t s) {
    if (reference(s) != candidate(s)) { fprintf(stderr,"mismatch: %" PRId64 "\n",s); exit(1); }
    ++checks;
}
int main(void) {
    /* Every Q15 output bucket, both sides of each rounding boundary. */
    for (int64_t q = -32769; q <= 32768; ++q) {
        for (int64_t delta = -2; delta <= 2; ++delta) check(q*32768+delta);
    }
    /* Every 16-bit sample multiplied by the four signed extremes/near extremes. */
    const int32_t edges[] = { INT16_MIN, INT16_MIN+1, -1, 0, 1, INT16_MAX-1, INT16_MAX };
    for (int32_t a=INT16_MIN; a<=INT16_MAX; ++a) {
        for (size_t j=0; j<sizeof edges/sizeof edges[0]; ++j) {
            int64_t p=(int64_t)a*edges[j];
            if (p < -INT64_C(1073709056) || p > INT64_C(1073741824)) return 2;
            check(p);
        }
    }
    for(int64_t d=0; d<1024; ++d) { check(INT64_MIN+d); check(INT64_MAX-d); }
    printf("Q15_HOST_REFERENCE_PASS cases=%" PRIu64 "\n", checks);
    return 0;
}
