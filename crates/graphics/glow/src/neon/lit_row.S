// lumen_glow_lit_row_neon: see the Rust wrapper that declares it for the contract (what it reads and writes).
// Rules for every file here (checked by a test): a leaf function, no stack, only registers a caller
// expects to lose (x0-x17, v0-v7, v16-v31). The Rust reference beside the wrapper is the meaning;
// a test compares the two on random and broken input, run as arm64 (D129, D134).
//
// In: x0 = the arguments, 8 bytes each: light, table, lin, srgb, src, dst, n (a multiple of 4, not 0), sr, sg, sb,
// alpha; s0 = dx, s1 = dy, s2 = the scale. Four pixels a step.
    .text
    .p2align 4
    .global lumen_glow_lit_row_neon
    .global _lumen_glow_lit_row_neon
lumen_glow_lit_row_neon:
_lumen_glow_lit_row_neon:
    ldr x1, [x0, #0]
    ldr x2, [x0, #8]
    ldr x3, [x0, #16]
    ldr x4, [x0, #24]
    ldr x5, [x0, #32]
    ldr x6, [x0, #40]
    ldr x7, [x0, #48]
    ldr x8, [x0, #56]
    ldr x9, [x0, #64]
    ldr x10, [x0, #72]
    ldr x11, [x0, #80]
    dup v16.4s, v0.s[0]
    fmul s17, s1, s1
    dup v18.4s, v2.s[0]
    dup v17.4s, v17.s[0]  // dy * dy
    ld1 {v20.4s}, [x1]  // the light's colour
    fmov v22.4s, #1.0
    movi v23.4s, #0
    mov w12, #0xf000  // 4095.0 = 0x457ff000
    movk w12, #0x457f, lsl #16
    dup v24.4s, w12
    fmov v28.4s, #4.0
    fmov s0, #1.0
    fmov s1, #2.0
    fmov s2, #3.0
    movi v19.4s, #0
    mov v19.s[1], v0.s[0]
    mov v19.s[2], v1.s[0]
    mov v19.s[3], v2.s[0]  // which pixel of the row
2:
    fmul v0.4s, v19.4s, v18.4s
    fadd v19.4s, v19.4s, v28.4s
    fadd v0.4s, v16.4s, v0.4s  // dx
    fmul v0.4s, v0.4s, v0.4s
    fadd v0.4s, v0.4s, v17.4s
    fsqrt v0.4s, v0.4s  // the distance, in table steps
    ldr w0, [x5], #4
    lsr w12, w0, w8
    lsr w13, w0, w9
    lsr w14, w0, w10
    add x12, x3, w12, uxtb #2
    add x13, x3, w13, uxtb #2
    add x14, x3, w14, uxtb #2
    ldr s29, [x12]
    ldr s30, [x13]
    ldr s31, [x14]
    ldr w0, [x5], #4
    lsr w12, w0, w8
    lsr w13, w0, w9
    lsr w14, w0, w10
    add x12, x3, w12, uxtb #2
    add x13, x3, w13, uxtb #2
    add x14, x3, w14, uxtb #2
    ld1 {v29.s}[1], [x12]
    ld1 {v30.s}[1], [x13]
    ld1 {v31.s}[1], [x14]
    ldr w0, [x5], #4
    lsr w12, w0, w8
    lsr w13, w0, w9
    lsr w14, w0, w10
    add x12, x3, w12, uxtb #2
    add x13, x3, w13, uxtb #2
    add x14, x3, w14, uxtb #2
    ld1 {v29.s}[2], [x12]
    ld1 {v30.s}[2], [x13]
    ld1 {v31.s}[2], [x14]
    ldr w0, [x5], #4
    lsr w12, w0, w8
    lsr w13, w0, w9
    lsr w14, w0, w10
    add x12, x3, w12, uxtb #2
    add x13, x3, w13, uxtb #2
    add x14, x3, w14, uxtb #2
    ld1 {v29.s}[3], [x12]
    ld1 {v30.s}[3], [x13]
    ld1 {v31.s}[3], [x14]
    fcvtzu v1.4s, v0.4s
    frintz v2.4s, v0.4s
    umov x12, v1.d[0]
    umov x14, v1.d[1]
    fsub v21.4s, v0.4s, v2.4s  // the share of the next step
    lsr x13, x12, #32
    lsr x15, x14, #32
    add x12, x2, w12, uxtw #3
    add x13, x2, x13, lsl #3
    add x14, x2, w14, uxtw #3
    add x15, x2, x15, lsl #3
    ldr q0, [x12]  // each step (coloured, white) and the one after it
    ldr q1, [x13]
    ldr q2, [x14]
    ldr q3, [x15]
    zip1 v4.4s, v0.4s, v1.4s
    zip1 v5.4s, v2.4s, v3.4s
    zip2 v6.4s, v0.4s, v1.4s
    zip2 v7.4s, v2.4s, v3.4s
    zip1 v0.2d, v4.2d, v5.2d  // coloured
    zip2 v1.2d, v4.2d, v5.2d  // white
    zip1 v2.2d, v6.2d, v7.2d  // coloured, the step after
    zip2 v3.2d, v6.2d, v7.2d
    fsub v2.4s, v2.4s, v0.4s
    fsub v3.4s, v3.4s, v1.4s
    fmul v2.4s, v2.4s, v21.4s
    fmul v3.4s, v3.4s, v21.4s
    fadd v0.4s, v0.4s, v2.4s
    fadd v4.4s, v1.4s, v3.4s
    fmul v1.4s, v0.4s, v20.s[0]
    fmul v2.4s, v0.4s, v20.s[1]
    fmul v3.4s, v0.4s, v20.s[2]
    fadd v1.4s, v29.4s, v1.4s  // what is there + light * coloured + white
    fadd v2.4s, v30.4s, v2.4s
    fadd v3.4s, v31.4s, v3.4s
    fadd v1.4s, v1.4s, v4.4s
    fadd v2.4s, v2.4s, v4.4s
    fadd v3.4s, v3.4s, v4.4s
    fminnm v1.4s, v1.4s, v22.4s
    fminnm v2.4s, v2.4s, v22.4s
    fminnm v3.4s, v3.4s, v22.4s
    fmaxnm v1.4s, v1.4s, v23.4s
    fmaxnm v2.4s, v2.4s, v23.4s
    fmaxnm v3.4s, v3.4s, v23.4s
    fmul v1.4s, v1.4s, v24.4s
    fmul v2.4s, v2.4s, v24.4s
    fmul v3.4s, v3.4s, v24.4s
    fcvtzu v1.4s, v1.4s
    fcvtzu v2.4s, v2.4s
    fcvtzu v3.4s, v3.4s
    umov x12, v1.d[0]
    umov x13, v2.d[0]
    umov x14, v3.d[0]
    ldrb w15, [x4, w12, uxtw]
    ldrb w16, [x4, w13, uxtw]
    lsl w15, w15, w8
    lsl w16, w16, w9
    orr w15, w15, w16
    ldrb w16, [x4, w14, uxtw]
    orr w15, w15, w11
    lsl w16, w16, w10
    orr w15, w15, w16
    str w15, [x6], #4
    lsr x12, x12, #32
    lsr x13, x13, #32
    lsr x14, x14, #32
    ldrb w15, [x4, w12, uxtw]
    ldrb w16, [x4, w13, uxtw]
    lsl w15, w15, w8
    lsl w16, w16, w9
    orr w15, w15, w16
    ldrb w16, [x4, w14, uxtw]
    orr w15, w15, w11
    lsl w16, w16, w10
    orr w15, w15, w16
    str w15, [x6], #4
    umov x12, v1.d[1]
    umov x13, v2.d[1]
    umov x14, v3.d[1]
    ldrb w15, [x4, w12, uxtw]
    ldrb w16, [x4, w13, uxtw]
    lsl w15, w15, w8
    lsl w16, w16, w9
    orr w15, w15, w16
    ldrb w16, [x4, w14, uxtw]
    orr w15, w15, w11
    lsl w16, w16, w10
    orr w15, w15, w16
    str w15, [x6], #4
    lsr x12, x12, #32
    lsr x13, x13, #32
    lsr x14, x14, #32
    ldrb w15, [x4, w12, uxtw]
    ldrb w16, [x4, w13, uxtw]
    lsl w15, w15, w8
    lsl w16, w16, w9
    orr w15, w15, w16
    ldrb w16, [x4, w14, uxtw]
    orr w15, w15, w11
    lsl w16, w16, w10
    orr w15, w15, w16
    str w15, [x6], #4
    subs x7, x7, #4
    b.ne 2b
    ret
