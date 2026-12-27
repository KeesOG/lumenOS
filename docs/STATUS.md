# Status (≤ 40 lines of ≤ 120 characters, newest only; history: HISTORY.md, tasks/, DRIVERS.md, AUDIT.md)

**Updated:** 2026-12-27 · **Milestone:** M4 phone basics (M3 apps core done) · Decisions D1–D143
## What runs today (reference phone only, unless a line says otherwise)
- Lumen is installed on `boot`: own PID 1, PIN screen, lock, home, Settings, 7 apps, Wi-Fi, battery, sleep.
- Renderer, toolkit, app sandbox, `.lum` apps, encrypted `/data`, PIN guard, developer mode: built, on device.
- 1 and 2 late frames of some 1150 in the last two runs, as the switcher opens (docs/SPEED.md part 6).
- Corpus: 393 phones, 378 Lineage devices read by Lumen's readers, 0 warnings. No second phone has run it.
## Decided 2026-12-20: the new look and SDK, "living light" (D121–D128, tasks/V1.md)
- Glass and one light for every app, one-space navigation with morphs, home cards + library, living type,
  haptics/sound tokens, colour from the sun; declarative SDK with live reload, four signature parts.
- Built, on the phone: living glass (lit lip, own shadow), smooth light from the tilt (D130), new home (Today card,
  search, library), quick settings (D131), living type (step 2), one space begun (step 3: windows and Settings
  grow out of their tiles), feel (step 6: motor; LED class), sky and accent by the sun, city picked in Settings (D138).
## Next, in order
1. **X1 done** (docs/tasks/X1.md): touch to glass 36.5 → 28–32 ms, 0 late frames in 37 gesture runs. Next: V1.
2. V1 step 1 built (glass, rim, shadows by one light, tier by GPU time). Apps stay open, frozen 5 s after hiding
   (D139); the switcher; home cards from apps (D140). SDK step 5: `lumenapp::kit` (only changes sent), 5 apps on
   it; the system lays them on the sky, their cards glass, with no code; glass bars over
   content; morphs; sheet, menu, folding title, tab bar (D126). Live reload: 0.8 s. In the browser: D143. Next: jobs.
3. W2 (D120): asleep, the radio passes on only this phone's packets (reference phone, on the charger: Wi-Fi
   wakes 40 → 3 per 100 s). Left: off the charger, second phone. Seen 12-20: screen off, no answer (not even
   ARP) for 8+ min, until the power key. A debugged phone stays awake (D135): flat in ~2 days off the charger.
4. H1 Phone health: checked start read from the bootloader (weak: unlocked) and the maker's patch level shown
   (12-20, reference phone). Next: `lum health`; its home tile becomes a card (D123).
5. Whole-system audit (12-27, AUDIT.md B1–B58): home 4.42 → 2.90 s after the kernel. Open: late frames in the
   switcher (B58), B21, B27, B29, B30, B46, B47, B49, B54; to decide: B51, B52. The rest built or fixed.
## Watch (seen, cause not found)
- `bootreason=kernel_panic` after a clean restart; pstore's one init panic record is stale (same over 3 boots).
- A phone whose bootloader names no storage would get its SD-card partitions locked (D115): untested.
- Thermal: `M cpu` 1309 with Lumen's loader, 1207 with the maker's. No service paths under `/system/vendor/`.
- `xtask run shell` beside the installed shell gets no composer (error 6): fbdev path; GPU time compares, pacing not.
## How to test
- `cargo xtask check` must print `check: ok` (read its exit status). After a start: backlight to 40; one client.
- Promote: `cargo xtask install` (writes `boot`, keeps a backup, restarts the phone). Then `lum pin`,
  unless the phone runs without one. Over Wi-Fi: set `LUM_NET` (address in `.private/phone-ip`).
- Test slot: `cargo xtask image && cargo xtask flash-recovery --boot`. Way back: Vol Up + Power → fastboot.
## Open questions for the maintainer
- One used phone per chip family (Qualcomm, Exynos, Tensor, Unisoc) would prove the real drivers.
- S1 bootloader part: decision still open.
