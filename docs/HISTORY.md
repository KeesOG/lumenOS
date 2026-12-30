# History: the status page as it stood on 2026-12-20, before it was cut short (not kept up; newest state is STATUS.md)

**Milestone then:** M4 phone basics (M3 apps core done). Decisions D1–D110. "Device" = proven on the reference phone.

## Done
- **Native boot** from `recovery`, later `boot`: PID 1 `lumen-init`, own bridge `lumd` and `lum`, input (D27).
  tasks/M2.md.
- **Graphics:** own binder + `hwsm`, vendor HALs on demand (80–106 ms), zero-copy scan-out at 59.6 fps (BENCH.md). G2
  renderer (D30), G3 toolkit (D32; open: minute repaint in a fade, text shaping D31 (3)). tasks/G3.md.
- **Apps (D49):** A1 sandboxed process, app protocol, C ABI and Rust SDK. A3 `.lum` packages through `appd` (D54). A4
  handles and picker grants (D40, D64). A5 own zero-copy surface (D9, D65, D66). tasks/A1.md.
- **A2 storage (D50–D53):** own ext4 formatter, dm-crypt AES-256-XTS. Keymaster `KeyGuard` (step 3) later.
- **S1 lockdown (D55–D62):** kernel module `lumen_hacc` (1 guess = 1.69 s), boot PIN screen, wrong-PIN limit,
  developer mode. The bootloader part was an open decision.
- **B1 battery (D67, D68, D70, D71):** gauge, dim, sleep, suspend, clean power-off, power menu. To watch: the USB
  bridge hung twice after a restart; bootreason reads `kernel_panic` after a clean restart. tasks/B1.md.
- **L1 look (D72–D75):** charging screen, start-up light, live sky, boot logo. To watch: a rare late frame.
  tasks/L1.md.
- **W1 Wi-Fi (D76–D81, D83):** wifid, keyboard, a real join; the shell as an init service (uid 8005). To watch: a
  restart ~2 min after the PIN (not seen 2026-12-18).
- **L2 (D84–D87):** home, lock, Settings, icons; Calculator, Phone, Messages. tasks/L2.md.
- **K1 app kit (D110):** `crates/graphics/style`, roles in the app protocol, Appearance in Settings with no late
  frame. Open then: state looks, images, the new Hello on the phone. tasks/K1.md.
- **H1 Phone health (D111).** Open then: checked start not read, activity needs the event log (FL8). tasks/H1.md.
- **Speed (D112):** SPEED.md. **Drivers as Android does (D113–D116):** DRIVERS.md.

## Audit 2026-12-18/19 (details of each F-number: AUDIT.md; D90–D98)
- F24–F35: two-slot mounts and the PIN guard without a chip key (host only), lock held by init, kernel switches, clone
  filter and app limits, app images proven plain, pinkey v2, strict lints in 16 parser crates, app message budget
  (flood and slow appd host-tested only), one wait in the shell.
- F36–F46: the corpus tool, readers for boot v3/v4, `init_boot` and `vendor_boot`, vendor modules loaded by init,
  phones without `super`, private ids (D100). Corpus: 14 phones, 0 gaps (read and built on the PC, not booted); a 15th
  (Galaxy S24) with config files only.
- F47–F50: links only on the bootloader's own storage, the virtual phone (`cargo xtask virt`), init's screens on KMS,
  `cargo xtask phone`.
- F51–F63: the installer (D102): try mode, `check`, `install`, `restore`, `programs`; programs image with a hash tree
  (D103), dm-verity values from the installer (D104), set-up mode (D105), first start (D106), phones without `super`
  (D107, virtual phone only). F54: the bridge survives a killed `lum` (700 kills on the device).
- F64: a try that writes only `boot` (D108): 35 of 37 partitions proven unchanged, the other two explained.
- The repository became public (github.com/KeesOG/lumenOS); its history starts at one clean commit.

## Open questions for the maintainer (then)
- One used phone per chip family (Qualcomm, Exynos, Tensor, Unisoc) proves the real drivers; the rest is corpus +
  virtual phone.
- After the maker-program work (D116): an audit of all core systems, everything firmware-related most thoroughly.
