#if defined(_MSC_VER) && defined(_M_X64)
#include <float.h>

/*
 * lazyusf2/r4300/fpu.h calls __control87_2 on _MSC_VER, which is only exported
 * on 32-bit x86 MSVC. On x64 MSVC, emulate it via _controlfp_s.
 */
int __cdecl __control87_2(
    unsigned int new_val,
    unsigned int mask,
    unsigned int *x86_cw,
    unsigned int *sse2_cw
) {
    unsigned int cur = 0;
    int rc = _controlfp_s(&cur, new_val, mask);
    if (x86_cw) {
        *x86_cw = cur;
    }
    if (sse2_cw) {
        *sse2_cw = cur;
    }
    return rc == 0 ? 1 : 0;
}
#endif
