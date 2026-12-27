// lumen_glow_sky_row_neon: see the Rust wrapper that declares it for the contract (what it reads and writes).
// Rules for every file here (checked by a test): a leaf function, no stack, only registers a caller
// expects to lose (x0-x17, v0-v7, v16-v31). The Rust reference beside the wrapper is the meaning;
// a test compares the two on random and broken input, run as arm64 (D129, D134).
//
// In: x0 = the arguments, 8 bytes each: consts, table, srgb, dst, n (a multiple of 4, not 0), x, sr, sg, sb, alpha;
// s0 = cx, s1 = dy, s2 = the scale. Four pixels a step.
    .text
    .p2align 4
    .global lumen_glow_sky_row_neon
    .global _lumen_glow_sky_row_neon
lumen_glow_sky_row_neon:
_lumen_glow_sky_row_neon:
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
    dup v16.4s, v0.s[0]
    fmul s17, s1, s1
    dup v18.4s, v2.s[0]
    dup v17.4s, v17.s[0]  // dy * dy
    ld1 {v20.4s, v21.4s}, [x1]  // the light's colour, the row's sky
    dup v25.4s, v21.s[0]
    dup v26.4s, v21.s[1]
    dup v27.4s, v21.s[2]
    fmov v22.4s, #1.0
    movi v23.4s, #0
    mov w12, #0xf000  // 4095.0 = 0x457ff000
    movk w12, #0x457f, lsl #16
    dup v24.4s, w12
    movi v28.4s, #4
    mov v19.s[0], w6  // the four columns
    add w12, w6, #1
    mov v19.s[1], w12
    add w12, w6, #2
    mov v19.s[2], w12
    add w12, w6, #3
    mov v19.s[3], w12
2:
    ucvtf v0.4s, v19.4s
    add v19.4s, v19.4s, v28.4s
    fsub v0.4s, v0.4s, v16.4s  // dx
    fmul v0.4s, v0.4s, v0.4s
    fadd v0.4s, v0.4s, v17.4s
    fmul v0.4s, v0.4s, v18.4s  // the table steps
    fcvtzu v1.4s, v0.4s
    frintz v2.4s, v0.4s
    umov x12, v1.d[0]
    umov x14, v1.d[1]
    fsub v2.4s, v0.4s, v2.4s  // the share of the next step
    lsr x13, x12, #32
    lsr x15, x14, #32
    add x12, x2, w12, uxtw #2
    add x13, x2, x13, lsl #2
    add x14, x2, w14, uxtw #2
    add x15, x2, x15, lsl #2
    ldr d3, [x12]  // each step and the one after it
    ldr d4, [x14]
    ld1 {v3.d}[1], [x13]
    ld1 {v4.d}[1], [x15]
    uzp1 v0.4s, v3.4s, v4.4s
    uzp2 v5.4s, v3.4s, v4.4s
    fsub v5.4s, v5.4s, v0.4s
    fmul v5.4s, v5.4s, v2.4s
    fadd v0.4s, v0.4s, v5.4s  // the halo here
    fmul v1.4s, v0.4s, v20.s[0]
    fmul v2.4s, v0.4s, v20.s[1]
    fmul v3.4s, v0.4s, v20.s[2]
    fadd v1.4s, v25.4s, v1.4s  // sky + light * halo
    fadd v2.4s, v26.4s, v2.4s
    fadd v3.4s, v27.4s, v3.4s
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
    ldrb w15, [x3, w12, uxtw]
    ldrb w16, [x3, w13, uxtw]
    lsl w15, w15, w7
    lsl w16, w16, w8
    orr w15, w15, w16
    ldrb w16, [x3, w14, uxtw]
    orr w15, w15, w10
    lsl w16, w16, w9
    orr w15, w15, w16
    str w15, [x4], #4
    lsr x12, x12, #32
    lsr x13, x13, #32
    lsr x14, x14, #32
    ldrb w15, [x3, w12, uxtw]
    ldrb w16, [x3, w13, uxtw]
    lsl w15, w15, w7
    lsl w16, w16, w8
    orr w15, w15, w16
    ldrb w16, [x3, w14, uxtw]
    orr w15, w15, w10
    lsl w16, w16, w9
    orr w15, w15, w16
    str w15, [x4], #4
    umov x12, v1.d[1]
    umov x13, v2.d[1]
    umov x14, v3.d[1]
    ldrb w15, [x3, w12, uxtw]
    ldrb w16, [x3, w13, uxtw]
    lsl w15, w15, w7
    lsl w16, w16, w8
    orr w15, w15, w16
    ldrb w16, [x3, w14, uxtw]
    orr w15, w15, w10
    lsl w16, w16, w9
    orr w15, w15, w16
    str w15, [x4], #4
    lsr x12, x12, #32
    lsr x13, x13, #32
    lsr x14, x14, #32
    ldrb w15, [x3, w12, uxtw]
    ldrb w16, [x3, w13, uxtw]
    lsl w15, w15, w7
    lsl w16, w16, w8
    orr w15, w15, w16
    ldrb w16, [x3, w14, uxtw]
    orr w15, w15, w10
    lsl w16, w16, w9
    orr w15, w15, w16
    str w15, [x4], #4
    subs x5, x5, #4
    b.ne 2b
    ret
