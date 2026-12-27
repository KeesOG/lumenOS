// lumen_text_coverage_neon: see the Rust wrapper that declares it for the contract (what it reads and writes).
// Rules for every file here (checked by a test): a leaf function, no stack, only registers a caller
// expects to lose (x0-x17, v0-v7, v16-v31). The Rust reference beside the wrapper is the meaning;
// a test compares the two on random and broken input, run as arm64 (D129, D134).
//
// In: x0 = acc, x1 = out, x2 = n (a multiple of 16, not 0).
// 16 cells a step in 32-bit integers with 20 bits of fraction: adding integers gives the same sum in any order, so
// the sums inside the four groups are made side by side, and the result is the reference's to the bit.
    .text
    .p2align 4
    .global lumen_text_coverage_neon
    .global _lumen_text_coverage_neon
lumen_text_coverage_neon:
_lumen_text_coverage_neon:
    movi v6.4s, #0  // zero, shifted in
    movi v7.4s, #0  // the running sum, in every lane
    movi v5.4s, #0x10, lsl #16  // 1.0
2:
    ld1 {v0.4s, v1.4s, v2.4s, v3.4s}, [x0], #64
    subs x2, x2, #16
    fcvtzs v0.4s, v0.4s, #20
    fcvtzs v1.4s, v1.4s, #20
    fcvtzs v2.4s, v2.4s, #20
    fcvtzs v3.4s, v3.4s, #20
    ext v16.16b, v6.16b, v0.16b, #12  // [0, a, b, c] of each group
    ext v17.16b, v6.16b, v1.16b, #12
    ext v18.16b, v6.16b, v2.16b, #12
    ext v19.16b, v6.16b, v3.16b, #12
    add v0.4s, v0.4s, v16.4s
    add v1.4s, v1.4s, v17.4s
    add v2.4s, v2.4s, v18.4s
    add v3.4s, v3.4s, v19.4s
    ext v16.16b, v6.16b, v0.16b, #8  // [0, 0, a, ab]
    ext v17.16b, v6.16b, v1.16b, #8
    ext v18.16b, v6.16b, v2.16b, #8
    ext v19.16b, v6.16b, v3.16b, #8
    add v0.4s, v0.4s, v16.4s
    add v1.4s, v1.4s, v17.4s
    add v2.4s, v2.4s, v18.4s
    add v3.4s, v3.4s, v19.4s
    add v0.4s, v0.4s, v7.4s  // and what came before the group
    dup v7.4s, v0.s[3]
    add v1.4s, v1.4s, v7.4s
    abs v0.4s, v0.4s
    dup v7.4s, v1.s[3]
    abs v1.4s, v1.4s
    add v2.4s, v2.4s, v7.4s
    umin v0.4s, v0.4s, v5.4s
    dup v7.4s, v2.s[3]
    abs v2.4s, v2.4s
    add v3.4s, v3.4s, v7.4s
    umin v1.4s, v1.4s, v5.4s
    dup v7.4s, v3.s[3]
    abs v3.4s, v3.4s
    umin v2.4s, v2.4s, v5.4s
    umin v3.4s, v3.4s, v5.4s
    shl v16.4s, v0.4s, #8  // times 255
    shl v17.4s, v1.4s, #8
    shl v18.4s, v2.4s, #8
    shl v19.4s, v3.4s, #8
    sub v0.4s, v16.4s, v0.4s
    sub v1.4s, v17.4s, v1.4s
    sub v2.4s, v18.4s, v2.4s
    sub v3.4s, v19.4s, v3.4s
    shrn v0.4h, v0.4s, #16
    shrn v2.4h, v2.4s, #16
    shrn2 v0.8h, v1.4s, #16
    shrn2 v2.8h, v3.4s, #16
    rshrn v0.8b, v0.8h, #4
    rshrn2 v0.16b, v2.8h, #4
    st1 {v0.16b}, [x1], #16
    b.ne 2b
    ret
