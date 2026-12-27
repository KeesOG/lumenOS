// lumen_text_edges_neon: see the Rust wrapper that declares it for the contract (what it reads and writes).
// Rules for every file here (checked by a test): a leaf function, no stack, only registers a caller
// expects to lose (x0-x17, v0-v7, v16-v31). The Rust reference beside the wrapper is the meaning;
// a test compares the two on random and broken input, run as arm64 (D129, D134).
//
// In: x0 = points (x, y pairs of f32), x1 = how many (at least 2), x2 = acc, x3 = w, s0 = w, s1 = h.
// The same operations in the same order as the reference, so the same cells to the bit. Every x is held to 0..w and
// every y to 0..h right before it becomes an index, so a cell written is at most acc[y * w + w + 1], y < h.
    .text
    .p2align 4
    .global lumen_text_edges_neon
    .global _lumen_text_edges_neon
lumen_text_edges_neon:
_lumen_text_edges_neon:
    mov v30.16b, v0.16b
    mov v30.s[1], v1.s[0]  // [w, h]
    movi v31.2d, #0
    fmov s29, #1.0
    fmov s28, #0.5
    fmov s27, #1.5
    ldr d2, [x0], #8
    fmaxnm v2.2s, v2.2s, v31.2s
    fminnm v2.2s, v2.2s, v30.2s  // where the edge starts
    sub x1, x1, #1
1:
    ldr d5, [x0], #8
    fmov s26, #1.0  // downward
    fmaxnm v5.2s, v5.2s, v31.2s
    mov v4.8b, v2.8b
    fminnm v5.2s, v5.2s, v30.2s  // where it ends, and the next one starts
    dup v6.2s, v4.s[1]
    dup v7.2s, v5.s[1]
    mov v2.8b, v5.8b
    fcmp s6, s7
    b.eq 9f
    b.lt 2f
    mov v16.8b, v4.8b  // upward: from its upper end, counted the other way
    mov v4.8b, v5.8b
    mov v5.8b, v16.8b
    mov v16.8b, v6.8b
    mov v6.8b, v7.8b
    mov v7.8b, v16.8b
    fneg s26, s26
2:
    fsub s16, s5, s4
    fsub s17, s7, s6
    fcvtzu w4, s6  // its first row
    fcvtpu w5, s7  // and the one past its last
    fdiv s25, s16, s17  // x for each y
    mul x7, x4, x3
    ucvtf s24, w4
    add x6, x2, x7, lsl #2  // the row's first cell
3:
    fadd s17, s24, s29
    fmaxnm s19, s24, s6
    fminnm s18, s17, s7
    fsub s18, s18, s19  // how much of the row it crosses
    fmul s19, s25, s18
    fmul s18, s18, s26  // d
    fadd s20, s4, s19
    fmaxnm s20, s20, s31
    fminnm s20, s20, s0  // x where it leaves the row
    fminnm s21, s4, s20
    fmaxnm s22, s4, s20
    fcvtzu w8, s21  // the first column it touches
    fcvtpu w9, s22  // and the one past its last
    ucvtf s23, w8
    add w10, w8, #1
    add x11, x6, x8, lsl #2
    cmp w9, w10
    b.hi 5f
    fadd s16, s4, s20  // in one column: by the edge's middle
    ldp s19, s22, [x11]
    fmul s16, s16, s28
    fsub s16, s16, s23
    fmul s16, s18, s16
    fsub s17, s18, s16
    fadd s22, s22, s16
    fadd s19, s19, s17
    stp s19, s22, [x11]
4:
    fmov s4, s20
    add w4, w4, #1
    fadd s24, s24, s29
    add x6, x6, x3, lsl #2
    cmp w4, w5
    b.lo 3b
    b 9f
5:
    fsub s16, s22, s21
    ucvtf s17, w9
    fsub s23, s21, s23  // fx0
    fsub s22, s22, s17
    fdiv s16, s29, s16  // s
    fadd s22, s22, s29  // fx1
    fsub s17, s29, s23
    fmul s19, s28, s16
    fmul s21, s19, s17
    fmul s19, s19, s22
    fmul s21, s21, s17  // a0
    fmul s19, s19, s22  // am
    ldr s17, [x11]
    fmul s22, s18, s21
    fadd s17, s17, s22
    str s17, [x11]
    add w12, w8, #2
    cmp w9, w12
    b.ne 6f
    fsub s17, s29, s21  // two columns
    ldr s22, [x11, #4]
    fsub s17, s17, s19
    fmul s17, s18, s17
    fadd s22, s22, s17
    str s22, [x11, #4]
    b 8f
6:
    fsub s22, s27, s23
    ldr s17, [x11, #4]
    fmul s22, s16, s22  // a1
    fsub s21, s22, s21
    fmul s21, s18, s21
    fadd s17, s17, s21
    str s17, [x11, #4]
    fmul s21, s18, s16  // a whole column's part
    sub w13, w9, w8
    sub w13, w13, #3  // whole columns
    ucvtf s17, w13
    add x11, x11, #8
    fmul s17, s17, s16
    fadd s22, s22, s17  // a2
    cbz w13, 71f
7:
    ldr s17, [x11]
    subs w13, w13, #1
    fadd s17, s17, s21
    str s17, [x11], #4
    b.ne 7b
71:
    fsub s22, s29, s22
    ldr s17, [x11]
    fsub s22, s22, s19
    fmul s22, s18, s22
    fadd s17, s17, s22
    str s17, [x11]
8:
    add x11, x6, x9, lsl #2
    fmul s19, s18, s19
    ldr s17, [x11]
    fadd s17, s17, s19
    str s17, [x11]
    b 4b
9:
    subs x1, x1, #1
    b.ne 1b
    ret
