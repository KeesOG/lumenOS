# Status (≤ 40 lines of ≤ 120 characters, newest only; history: HISTORY.md, tasks/, DRIVERS.md, AUDIT.md)

**Updated:** 2027-01-01 · **Milestone:** M4 phone basics (M3 apps core done) · Decisions D1–D158
## What runs today (reference phone only, unless a line says otherwise)
- Installed on `boot`: own PID 1, PIN screen, lock, home, Settings, 9 apps, Wi-Fi, battery, sleep.
- Renderer, toolkit, app sandbox, `.lum` apps, encrypted `/data`, PIN guard, developer mode.
- "Living light" (D121–D128, V1.md): glass, light from the tilt, home with cards, search and library, quick settings,
  living type, haptics (LED class), sky and accent by the sun. Screens flow into each other (D156).
- Apps stay open, frozen 5 s after hiding (D139); switcher; cards from apps (D140); Settings > Apps shows what they
  hold and did in the background (D152). SDK: `lumenapp::kit`, 6 apps on it, live reload in 0.8 s.
- Clock with alarms (A6.md; real sleep untried). Typing in every app, and Notes (N1.md); locked notes (D155) and the
  app keys behind them: the PIN path ran on the virtual phone only.
- Lists move between pixels; a finger is followed more evenly (D151), not wholly: AUDIT W11, later.
- Corpus: 393 phones (378 Lineage) read; 396 gaps, 378 of them no full policy. No second phone has run Lumen.
## Next, in order
1. R1 the browser (D157, D158): the fetch service runs on the phone (steps 1, 2). Next: the
   right time from the network, then apps asking for the internet.
   Then N1 step 6 (drawing in notes) and what is left of V1.
2. W2 (D120): asleep, the radio passes on only this phone's packets (Wi-Fi wakes 40 → 3 per 100 s, on the charger).
   Left: off the charger, a second phone. Seen 12-20: screen off, no answer (not even ARP) for 8+ min, until the power
   key. A debugged phone stays awake (D135): flat in ~2 days off the charger.
3. H1 Phone health: checked start read from the bootloader (weak: unlocked) and the maker's patch level are shown.
   Next: `lum health`; its home tile becomes a card (D123).
4. Whole-system audit (AUDIT.md B1–B61, V): home 4.42 → 2.90 s after the kernel. Open: B21, B27, B29, B30, B46, B47,
   B60. B54 (D146): built, unrun.
5. S2 (D149): the secure world keeps the PIN's key, a chip counts the guesses (Weaver); memory tagging (S20): proven on
   the virtual phone only, as is the start-over screen (D150). Next: Trusty's and OP-TEE's daemons.
## Watch (seen, cause not found)
- `bootreason=kernel_panic` after a clean restart (pstore's record is stale). No service paths under `/system/vendor/`.
- A phone whose bootloader names no storage would get its SD-card partitions locked (D115): untested.
- The virtual phone's new-PIN run hung once beside compiling (2027-01-01); alone it passed. Typed too early?
- Thermal: `M cpu` 1309 with Lumen's loader, 1207 with the maker's.
- `xtask run shell` beside the installed shell gets no composer (error 6): fbdev path; GPU time compares, pacing not.
## How to test (steps: `.claude/skills/lumen-phone`)
- `cargo xtask check` must print `check: ok` (read its exit status). One client at a time; backlight to 40 after a
  start.
- Promote: `cargo xtask install` (writes `boot`, keeps a backup, restarts), then `lum pin` unless it runs without one.
- Test slot: `cargo xtask image && cargo xtask flash-recovery --boot`. Way back: Vol Up + Power → fastboot.
## Open questions for the maintainer
- A used phone per chip family would prove the real drivers (and S2). S1 bootloader part: decision still open.
