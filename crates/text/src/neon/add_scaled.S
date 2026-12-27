// lumen_text_add_scaled_neon: see the Rust wrapper that declares it for the contract (what it reads and writes).
// Rules for every file here (checked by a test): a leaf function, no stack, only registers a caller
// expects to lose (x0-x17, v0-v7, v16-v31). The Rust reference beside the wrapper is the meaning;
// a test compares the two on random and broken input, run as arm64 (D129, D134).
//
// In: x0 = acc (x, y pairs of f32), x1 = dx, x2 = dy, x3 = n (a multiple of 4, not 0), s0 = the scale.
    .text
    .p2align 4
    .global lumen_text_add_scaled_neon
    .global _lumen_text_add_scaled_neon
lumen_text_add_scaled_neon:
_lumen_text_add_scaled_neon:
2:
    ldr q1, [x1], #16
    ldr q2, [x2], #16
    ld2 {v4.4s, v5.4s}, [x0]
    fmul v1.4s, v1.4s, v0.s[0]
    fmul v2.4s, v2.4s, v0.s[0]
    subs x3, x3, #4
    fadd v4.4s, v4.4s, v1.4s
    fadd v5.4s, v5.4s, v2.4s
    st2 {v4.4s, v5.4s}, [x0], #32
    b.ne 2b
    ret
