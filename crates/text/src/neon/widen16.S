// lumen_text_widen16_neon: see the Rust wrapper that declares it for the contract (what it reads and writes).
// Rules for every file here (checked by a test): a leaf function, no stack, only registers a caller
// expects to lose (x0-x17, v0-v7, v16-v31). The Rust reference beside the wrapper is the meaning;
// a test compares the two on random and broken input, run as arm64 (D129, D134).
//
// In: x0 = src (i16, high byte first), x1 = dst (f32), x2 = n (a multiple of 8, not 0).
    .text
    .p2align 4
    .global lumen_text_widen16_neon
    .global _lumen_text_widen16_neon
lumen_text_widen16_neon:
_lumen_text_widen16_neon:
2:
    ldr q0, [x0], #16
    subs x2, x2, #8
    rev16 v0.16b, v0.16b
    sxtl v1.4s, v0.4h
    sxtl2 v2.4s, v0.8h
    scvtf v1.4s, v1.4s
    scvtf v2.4s, v2.4s
    stp q1, q2, [x1], #32
    b.ne 2b
    ret
