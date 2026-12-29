# Status (≤ 40 lines of ≤ 120 characters, newest only; history: HISTORY.md, tasks/, DRIVERS.md, AUDIT.md)

**Updated:** 2026-12-29 · **Milestone:** M4 phone basics (M3 apps core done) · Decisions D1–D155
## What runs today (reference phone only, unless a line says otherwise)
- Lumen is installed on `boot`: own PID 1, PIN screen, lock, home, Settings, 7 apps, Wi-Fi, battery, sleep.
- Renderer, toolkit, app sandbox, `.lum` apps, encrypted `/data`, PIN guard, developer mode: built, on device.
- 0 late frames of 4,219 (SPEED.md part 6); a finger is followed evenly since 12-29 (D151). Late apps: uncounted.
- Corpus: 393 phones (378 Lineage) read; 396 gaps, 378 of them no full policy. No second phone has run it.
## Decided 2026-12-20: the new look and SDK, "living light" (D121–D128, tasks/V1.md)
- Glass, one light, morphs, home cards + library, living type, haptics, sun colour, SDK with live reload.
- Built, on the phone: living glass (lit lip, own shadow), smooth light from the tilt (D130), new home (Today card,
  search, library), quick settings (D131), living type (step 2), one space begun (step 3: windows and Settings
  grow out of their tiles), feel (step 6: motor; LED class), sky and accent by the sun, city picked in Settings (D138).
## Next, in order
1. V1 step 1 built (glass, rim, shadows by one light, tier by GPU time). Apps stay open, frozen 5 s after hiding
   (D139); the switcher; home cards from apps (D140). SDK step 5: `lumenapp::kit` (only changes sent), 5 apps on
   it; the system lays them on the sky, their cards glass, with no code; glass bars over
   content; morphs; sheet, menu, folding title, tab bar (D126). Live reload: 0.8 s. Settings > Apps shows what
   apps hold and did in the background (D152). Clock and alarms work (A6.md; real sleep untried). Next: N1.md (Notes).
2. W2 (D120): asleep, the radio passes on only this phone's packets (reference phone, on the charger: Wi-Fi
   wakes 40 → 3 per 100 s). Left: off the charger, second phone. Seen 12-20: screen off, no answer (not even
   ARP) for 8+ min, until the power key. A debugged phone stays awake (D135): flat in ~2 days off the charger.
3. H1 Phone health: checked start read from the bootloader (weak: unlocked) and the maker's patch level shown
   (12-20, reference phone). Next: `lum health`; its home tile becomes a card (D123).
4. Whole-system audit (12-27, AUDIT.md B1–B61): home 4.42 → 2.90 s after the kernel. Driver
   system audited (AUDIT.md V). Open: B21, B27, B29, B30, B46, B47, B60. B54 (D146): built, unrun.
5. S2 (D149): the secure world keeps the PIN's key, a chip counts the guesses (Weaver); memory tagging (S20):
   proven on the virtual phone only, as is the start-over screen (D150). Next: Trusty's and OP-TEE's daemons.
## Watch (seen, cause not found)
- `bootreason=kernel_panic` after a clean restart (pstore's record is stale). No service paths under `/system/vendor/`.
- A phone whose bootloader names no storage would get its SD-card partitions locked (D115): untested.
- Thermal: `M cpu` 1309 with Lumen's loader, 1207 with the maker's.
- `xtask run shell` beside the installed shell gets no composer (error 6): fbdev path; GPU time compares, pacing not.
## How to test
- `cargo xtask check` must print `check: ok` (read its exit status). After a start: backlight to 40; one client.
- Promote: `cargo xtask install` (writes `boot`, keeps a backup, restarts the phone). Then `lum pin`,
  unless the phone runs without one. Over Wi-Fi: set `LUM_NET` (address in `.private/phone-ip`).
- Test slot: `cargo xtask image && cargo xtask flash-recovery --boot`. Way back: Vol Up + Power → fastboot.
## Open questions for the maintainer
- A used phone per chip family would prove the real drivers (and S2). S1 bootloader part: decision still open.
