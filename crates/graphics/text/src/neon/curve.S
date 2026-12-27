// lumen_text_curve_neon: see the Rust wrapper that declares it for the contract (what it reads and writes).
// Rules for every file here (checked by a test): a leaf function, no stack, only registers a caller
// expects to lose (x0-x17, v0-v7, v16-v31). The Rust reference beside the wrapper is the meaning;
// a test compares the two on random and broken input, run as arm64 (D129, D134).
//
// In: x0 = the curve (p0, c, p1: six f32), x1 = out (x, y pairs of f32), x2 = groups of 4 points (not 0), s0 = the
// step in t. Point i (from 1) is at t = i * step.
    .text
    .p2align 4
    .global lumen_text_curve_neon
    .global _lumen_text_curve_neon
lumen_text_curve_neon:
_lumen_text_curve_neon:
    ld1 {v1.4s}, [x0], #16
    ldr d2, [x0]
    dup v3.4s, v0.s[0]  // the step
    movi v4.4s, #1
    movi v5.4s, #1
    movi v6.4s, #2
    mov w9, #3
    mov v4.s[1], v6.s[0]
    mov v4.s[2], w9
    movi v6.4s, #4
    mov v4.s[3], v6.s[0]  // i = [1, 2, 3, 4]
    ucvtf v4.4s, v4.4s
    ucvtf v6.4s, v6.4s
    fmov v7.4s, #1.0
2:
    fmul v16.4s, v4.4s, v3.4s  // t
    fadd v4.4s, v4.4s, v6.4s
    subs x2, x2, #1
    fsub v17.4s, v7.4s, v16.4s  // u
    fmul v18.4s, v17.4s, v17.4s  // u * u
    fadd v19.4s, v17.4s, v17.4s
    fmul v20.4s, v16.4s, v16.4s  // t * t
    fmul v19.4s, v19.4s, v16.4s  // 2 * u * t
    fmul v22.4s, v18.4s, v1.s[0]
    fmul v23.4s, v18.4s, v1.s[1]
    fmul v24.4s, v19.4s, v1.s[2]
    fmul v25.4s, v19.4s, v1.s[3]
    fmul v26.4s, v20.4s, v2.s[0]
    fmul v27.4s, v20.4s, v2.s[1]
    fadd v22.4s, v22.4s, v24.4s
    fadd v23.4s, v23.4s, v25.4s
    fadd v22.4s, v22.4s, v26.4s
    fadd v23.4s, v23.4s, v27.4s
    st2 {v22.4s, v23.4s}, [x1], #32
    b.ne 2b
    ret
