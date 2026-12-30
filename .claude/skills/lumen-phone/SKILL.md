---
name: lumen-phone
description: How to check Lumen work on the reference phone - reach it (Wi-Fi or USB), install a build to boot, run a test image on recovery, wait for it to come back, take logs and screenshots, and stay inside the device-safety rules. Use before any step that pushes, installs, flashes, reboots or reads from the phone, or when a phone_* MCP tool or `lum` call fails.
---

# Working with the reference phone

It is one of a kind. CLAUDE.md "Device safety" is law: it lists the only partitions you may write. The stock backup is
read-only.

## Reaching it
- **MCP tools** (`phone_info`, `phone_run`, `phone_screenshot`, `phone_tap`…, server `lumen` in `.mcp.json`) are for
  quick looks. They go over Wi-Fi when `.private/phone-ip` holds the address (`LUM_NET_FILE`), else over USB.
- **CLI**: `LUM_NET=$(cat .private/phone-ip) target/debug/lum <cmd>` (or `LUM_NET_FILE=.private/phone-ip`). Wrap every
  call in `timeout` (20 s for a request; installs longer): the link can be weak.
- Never print the phone's address: pipe output through `sed -E 's/[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+/x.x.x.x/g'`.
- One bridge client at a time; one device job at a time.

## Is it up?
Poll a real condition, never a fixed sleep: loop on `timeout 10 lum info | grep -q native=true` (Wi-Fi is back about 20
s after a restart). Over USB: watch `lsusb` for `1d6b:0104` to go and come back.

## Installing a build (no asking needed; say what is written)
1. `cargo xtask check` must print `check: ok` (read its exit status, not through a pipe). It also runs changes to init,
   storage, Wi-Fi or `lumd` on the virtual phone: a build that does not boot or join Wi-Fi leaves a cable-less phone
   unreachable.
2. `cargo xtask install` (with `LUM_NET` set): writes `boot`, keeps a backup, restarts. It must say "written whole".
3. Wait (above). Then `lum pin`, unless `.private/no-pin` exists (debug image without PIN, D118).
4. Backlight low: `lum write /sys/class/leds/lcd-backlight/brightness 40`. Restart the shell if it started at full light
   (it takes the level it finds as its "bright").

## Test image (changes nothing on `boot`)
`cargo xtask image && cargo xtask flash-recovery --boot`. Read what you need, then reboot yourself (`phone_reboot`):
never sit out the image's timer. Way back if all fails: Vol Up + Power, fastboot.

## Looking
- Screenshot: `phone_screenshot` / `lum shot .private/screenshots/<name>.png` (never in the repository). Check layout,
  touch targets of at least 48 px, motion.
- Logs: `phone_logs` / `lum run dmesg`. Read right after the event: the kernel ring holds only about 25 s when idle (a
  maker's audio-clock line floods it).
- Input: `lum tap`, `swipe`, `key`, `input --recent 5`. `swipe … fits` is a slow finger as a cheap panel reports it;
  `rest 600` holds still before lifting. Settings closes with its Done button (top right), not the back key.
- A second shell from the bridge (`cargo xtask run shell -- …`) runs as root and stays at the lock screen: init's lock
  does not answer it. On exit it leaves the backlight at 255 and screenshots stale: set the backlight to 40 and restart
  the service shell (`lum run kill <shell pid>`; init starts it again).

## Never
- Write a partition that is not on CLAUDE.md's list.
- Run any Android program on the phone, debugging included (D63): no `/system/bin/sh`, no toybox.
- Put the phone's address, Wi-Fi names or anything personal into the repository or a screenshot.

## When a tool is missing
If a check needs something `lum` or its MCP server cannot do, add it to `tools/lum` (CLI in `main.rs`, tool in `mcp.rs`)
as part of the task, and add the line here.
