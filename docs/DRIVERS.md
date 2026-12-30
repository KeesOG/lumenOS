# Drivers: Lumen against Android/LineageOS on the reference phone · 2026-12-19

Android's `init` runs the system's and the vendor's start scripts whole; that way is proven on every Android phone.
Lumen reads the vendor's scripts itself and starts vendor services only when something asks for them. This audit lists
where the vendor's drivers get **less or other** than Android gives them, from one boot's log of the reference phone
and its own files (corpus). **Rule from the maintainer (2026-12-19): do it as Lineage/Android does, or better; do not
reinvent what is proven.** Not known for any line: whether stock Android shows the same kernel message (no stock log
was taken). Sections 1 to 5 are the audit as found; what was done since is marked there, and in sections 6, 8 and 9.

## 1. What Android starts and Lumen does not
The vendor's scripts declare 103 services. Android starts the 63 that are not `disabled` (classes `core`, `hal`,
`main`, `default`, `late_start`). Lumen ran 10 at the time; section 9 has the present list.

| Not started | What it does for a driver | Seen without it | Weight / state |
|---|---|---|---|
| `thermal_manager`, `thermal`, `thermalloadalgod`, thermal HAL | load the maker's thermal policy into the kernel's thermal driver, watch temperatures | kernel: "failed to open task file" ×9, "Get ACTIVE_TABLE failed"; the kernel ran on its built-in policy | **high**: heat limits are safety. The table is now loaded by Lumen (section 9) |
| `spm_script` (one-shot, `core`) | loads the sleep controller's firmware/settings | nothing | none: the phone ships no `/vendor/bin/spm_loader` and its kernel makes no `/dev/spm`, so the script line is dead here |
| `nvram_daemon` (one-shot, `core`), `nvram-hidl` | hands calibration from `nvdata` to drivers (Wi-Fi, Bluetooth, sensors, gauge) | `wlan_assistant`: "Unable to access mac file"; Wi-Fi works | medium; stays off (section 9) |
| `fuelgauged_nvram` | thought to keep the gauge's learned battery data; it does not (section 9) | kernel: "MTK_FG: Save old_data fail" ×4, gauge "init failed" ×5 (then runs) | the failed save is fixed by the writable copy (D114, section 8) |
| `pq-2-2` | picture-quality settings of the display driver | composer: "libpq_cust.so absent"; colours are the driver's defaults | low–medium |
| `ccci_mdinit`, `ccci_fsd`, `ccci_rpcd`, RIL | start the modem | no modem: no calls or data (not built yet, ROADMAP) | later |
| audio, camera, sensors, Bluetooth, GNSS, vibrator (kernel paths built: `power::vibrator`), light, health, power HALs | each block's HAL | blocks Lumen has no client for yet; light/battery/power use kernel-standard files instead | later / by design |
| `aee_aedv*`, loggers (`emdlogger`, `connsyslogger`, `mnld` debug) | the maker's crash and log collectors | nothing | **keep off** (better than Android: less code, nothing collected) |

## 2. What Android's own start script sets up and Lumen does not
Android's `init.rc` (599 set-up lines on this phone) is not run: it is Android's, not the vendor's.

| Missing | Who expects it | Seen | Weight / state |
|---|---|---|---|
| Control groups: `/dev/cpuset`, `/dev/cpuctl`, `/dev/stune` (top-app, foreground, background, rt…), `/dev/blkio` | the vendor's scripts (`writepid` on 12 services), the maker's scheduler boost, HAL processes (`libprocessgroup`) | kernel: "perf boost for stune group no exist" ×6; composer and allocator: "Failed to find HighPerformance task profile" | **high**; groups done, the HALs' own thread profiles not (section 6) |
| Service options `priority`, `ioprio`, `writepid`, `rlimit` | vendor scripts: 1, 11, 12, 1 uses (composer: `ioprio rt 4`) | Lumen's reader ignored them | **high**; done (section 6) |
| Scheduler and memory settings (`sched_latency_ns`, `sched_wakeup_granularity_ns`, `dirty_*`, `overcommit_memory`, …) | the kernel as Android tunes it | kernel defaults | medium |
| zram swap (`swapon_all`, left undone) | memory under pressure | no swap; 3.7 of 3.9 GB free today | low now |
| `restorecon`, SELinux labels | SELinux | none loaded (LINEAGE.md gap 2) | DECISION |
| tracing, perf, bootreceiver lines | Android's debugging | nothing | keep off |

## 3. Kernel driver messages worth a look
- Touch: `fts_write: i2c_transfer(write) fail` ×3 with `i2c-0 addr 0x38 ACK error`. Touch works; when they happen
  (sleep? start?) is not known.
- `i2c-1 addr 0x67 ACK error` ×3: device not identified.
- Wi-Fi: `mtsoc1_0_patch_e1_hdr.bin`, `wifi.cfg`, `txpowerctrl.cfg`, `WMT_STEP.cfg` are asked for and not on the phone
  at all, so Android cannot give them either: harmless. `rgx.fw.22.87…` likewise; the GPU runs.
- SD slot (`msdc1` command errors): an empty slot being probed.
- `chmod /sys/kernel/debug` refused, writes under read-only `nvdata`/`protect`: Lumen keeps those partitions read-only
  on purpose (never-write list); Android mounts them writable. Decided since: the vendor's daemons get a writable copy
  elsewhere (D114).

## 4. What Lumen does better than Android here (keep)
Vendor services run only when needed and only as the vendor's scripts declare (user, groups, capabilities). A HAL may
register only the names its script declares (seen: a supplicant interface refused). The maker's loggers and crash
collectors never run. No Android process at all (D63).

## 5. Order proposed
1. Service options and the control-group tree: done (section 6).
2. The driver helpers Android starts at boot and the kernel waits for or reads from (widens D68/D80): decided as D113,
   narrowed by D116 (sections 8 and 9).
3. Kernel settings Android writes that a vendor kernel is tuned for (scheduler, dirty pages): open.
4. The i2c messages: open.

## 6. Done (reference phone)
**Step 1, 2026-12-19.** The scripts' `priority`, `ioprio`, `writepid` and `rlimit` lines are applied when a service
starts (`vendorrc::script`, `lsys::run_as_tuned`). The control groups are made before the vendor's scripts run
(`vendorrc::cgroups`): the controllers come from the kernel's `/proc/cgroups`, the groups are Android's base set plus
every one the scripts name.
- On the phone: cpuset (7 groups), cpu (1), schedtune (5).
- Vendor script lines that now find their files: init 8 -> 13, post-fs-data 245 -> 257, boot 99 -> 107, boot_completed
  22 -> 33.
- The kernel's "perf boost for stune group no exist" is gone (6 -> 0). The composer runs in `cpuset/system-background`
  with its I/O class, as under Android. Wi-Fi and the screen as before.
- Not done: the HALs' own thread profiles (`libprocessgroup` wants Android's `task_profiles.json` and the group list
  file Android's init writes).

## 7. Phones we do not have: Lineage's repositories as the corpus (D99)
`tools/corpus/lineage-fetch.py` makes a corpus folder per maintained LineageOS device (378 codenames in Lineage's own
list) from its device trees and the maker's files Lineage tracks: start scripts, device rules, storage tables, HAL
lists, HAL programs. `cargo run -p corpus` runs Lumen's readers over each.

**Result, 2026-12-19, all 378** (278 Qualcomm, 27 Exynos, 22 Amlogic, 21 Tensor, 18 MediaTek, 12 Tegra): 30 500
services and 84 995 device rules read, **0 warnings, no user or group name unknown**. Gaps shown: the SELinux policy
on all (these are source trees placed by rule of thumb, and Lineage builds the policy), an empty HAL list on 10
(Lineage ships those lists with the HALs it builds), no hardware name or storage table found on 3. This proves the
readers take what those phones' scripts say; it does not prove Lumen starts on them.

## 8. Open design: which helpers start at boot (D113), without names in code
"Every one-shot of the vendor's boot classes" is not safe: on the reference phone that set holds the modem's starter,
and a modem powered up with nothing controlling it is not acceptable. Instead the rule reads the vendor's own SELinux
policy, which says what each service may write.

**Thermal helpers, built and on the reference phone, 2026-12-19** (`Rules::feeds`, `Rules::driver_half`; corpus line
`helpers`). A service is one when all of this holds:
- its domain may write a type the policy gives to the kernel's thermal tree (`/devices/virtual/thermal`,
  `/class/thermal`, or the real device paths of `/sys/class/thermal`; `Policy::label_of`); a domain that may write all
  of sysfs does not count;
- a normal boot starts it (its class) and it is not kept off;
- it is not a HAL's server by the policy (`halserverdomain`), not a shell by its label, and its file is a program
  (ELF).

On the 15 phones that ship a policy this names `thermal_manager` on the reference phone and `thermal-engine` on all 7
Qualcomm phones (6 lack the program file in the corpus, so scripts cannot be told apart there). It names nothing on 3
Exynos, Unisoc T612 and one Pixel: their thermal policy is a HAL or in the kernel. With it the kernel took the
vendor's limits (`tscpu_write_atm_setting`, `tscpu_write_ctm`, `tscpu_bind binding OK`), where before no limit table
was loaded. Proven on the reference phone only; a Qualcomm `thermal-engine` (a daemon that stays and opens sockets) is
untested. Open: init does not yet take a service under `/system/vendor/` (older phones) as the vendor's.

**Battery, 2026-12-19.** The policy rule names nothing for the battery on the reference phone: the gauge's daemons may
only read `/sys/class/power_supply` and talk to the kernel another way. A second rule, starting what the vendor's
`on charger` blocks name, was built and then **removed** on 2026-12-20 (D116, section 9). With the writable copy of
the calibration partitions (D114: an overlay of the partition below and a directory on Lumen's encrypted data above; 5
of 5 mounted so on the device) the gauge saves what it learned (`nvcfg/fg/old_fg_data`) and reads it back after a
restart (`GM3_old_data`, `NVRAM_ready 1`), which it could not before; the kernel's "Save old_data fail" went 1 -> 0 a
start.

**Partition lock (D115), built and on the reference phone, 2026-12-19.** The kernel holds 35 partitions read-only
(`nvram`, `proinfo`, `nvdata`, `boot` read back as 1; `userdata` and `super` 0). Lumen's installer wrote `boot`
through it five times, read back identical; Wi-Fi online, no late frame. On a phone whose bootloader names no storage
controller, a card's or USB disk's partitions are locked too.
- *Whole-disk nodes.* On newer kernels a read-only disk makes every partition read-only, so the disk itself is not
  locked: installed, a whole disk of the phone's own storage (by the bootloader's word) gets no device node. Device:
  `mmcblk0` and its boot areas are gone from `/dev/block`, 304 nodes instead of 308. A phone whose bootloader names no
  storage keeps them.
- *Found on the way.* std waits on `/dev/random` before it reads `/dev/urandom` while the kernel's pool fills, so init
  makes that node first too (the crash store held an init panic "failed to generate random data: NotFound" at 1.35 s,
  of unknown date; six starts after the change showed none new). Dev builds mount the kernel's crash store at
  `/sys/fs/pstore`.

## 9. Every maker program that runs on the reference phone, and why (D116)
As of 2026-12-20 (unlocked, Wi-Fi on, home screen). All proofs are from the reference phone only.

| Program | Runs | Need it serves | Own code instead? |
|---|---|---|---|
| `fuelgauged` | always | the kernel's gauge driver waits for it (charge %) | no: the gauge's algorithm is in it, closed |
| ~~`fuelgauged_nvram`~~ | **no longer started** (2026-12-20) | hands the gauge a factory calibration value | not replaced: it did nothing on Lumen |
| ~~`thermal_manager`~~ | **no longer run** (2026-12-19) | loads the maker's temperature limits into the kernel | **done**: `power::thermal_table` |
| ~~`wmt_loader`~~ | **no longer run** (2026-12-20) | starts the Wi-Fi/Bluetooth chip's driver | **done**: `init/connsys.rs` |
| ~~`wmt_launcher`~~ | **no longer run** (2026-12-20) | hands the chip its firmware at its first power-on | **done**: `init/connsys.rs` (`feed`) |
| ~~`wlan_assistant`~~ | **no longer run** (2026-12-20) | hands Wi-Fi calibration to the driver | **done**: `init/connsys.rs` (`calibrate`) |
| keymaster HAL | always | the chip key that guards the PIN (D111) | no: talks to the trusted side |
| allocator, composer HALs | always | the screen | no (closed), until a mainline display path |
| Wi-Fi HAL, `wpa_supplicant` | while Wi-Fi is on | Wi-Fi | the supplicant is the maker's build of the open hostap; Wi-Fi sign-in cryptography is never Lumen's own (D16). The HAL perhaps |
| `nvram_daemon` | **not started** | Bluetooth and sensor calibration (Wi-Fi works without it) | nothing waits for it today |

### Least privilege for what still runs
Attacker stopped: one who has taken over such a daemon and runs another program whose file grants capabilities. The
bounding set was all 38 before. Wi-Fi online, no late frame.
- **Not root, no `capabilities` line in its script (2026-12-19):** the bounding set is cut to what its own program
  file grants (its `security.capability` attribute, read before the start). Read from `/proc/<pid>/status`:
  `fuelgauged` and keymaster none, composer and allocator one (`sys_nice`), the Wi-Fi service three.
- **Started as root, no `capabilities` line (2026-12-20):** cut to the capabilities the vendor's own policy gives its
  domain (`Policy::capabilities`: the domain's rules and its attributes'); a domain the policy marks permissive is
  left alone. The supplicant went from 38 to 4 (network admin, raw sockets, change user, change group:
  `CapBnd 0x30c0`) and still drops to its own user holding 2. Not covered: a program whose policy is wider than it
  needs keeps that width.

### `thermal_manager`: Lumen's own loader (2026-12-19)
The maker's table (`/vendor/etc/.tp/thermal.conf`) is plain text behind a fixed letter shift (each character moved up
by its place in the line, counted in tens): pairs of a kernel file and the words to write to it.
`power::thermal_table` decodes it and writes each pair, only to a file that exists directly in `/proc/driver/thermal`,
`/proc/mtkcooler` or `/proc/mtktz`, only plain text, nothing ever created (tests: the phone's real lines, a table that
names `/etc/passwd`, `..`, a sub-directory, control bytes, junk). The maker's program ran as root with every
capability and loaded a closed library.
- Proof: all 48 files the table names read back the same after the maker's program and after Lumen's loader, but for
  live temperatures and one value the kernel works out itself from an input of 0 (`M cpu` 1309 instead of 1207; same
  input line, `tscpu_write_atm_setting input 0 2000 10 15 1 685 0 280 0`). 35 settings written; the 3 files the kernel
  does not have are the same 3 the maker's program could not write.
- Other MediaTek phones: untested. A phone without the table or the directories is left as it was: its thermal daemon,
  if the policy names one, is started.

### `wmt_loader`: Lumen's own calls (2026-12-20)
Read from the program's 15 KB of code and the kernel's log. On the detect device (`/dev/wmtdetect`): ask which chip
the processor carries, set it, clean up the detect driver, start the chip's driver; then report the chip
(`persist.vendor.connsys.chipid`) and "ready" (`vendor.connsys.driver.ready`). `init/connsys.rs` makes the same four
calls (14 to 19 ms) and init reports both properties, so the vendor's blocks that wait for "ready" run as before (4
blocks, 6 steps: the Wi-Fi, Bluetooth, GPS and FM drivers).
- Which service is the maker's loader is read from the vendor's policy: the one-shot allowed to write that device
  node. It is held until Lumen's calls end, and not run when they succeeded.
- The device's node exists only once init's loop has handled its event, so Lumen's calls wait for that. The driver's
  start asks for a firmware file that this same loop must answer, so the calls run on a thread (on the loop they took
  61 s, the kernel's firmware time-out).
- Proof: 3 starts of 3 with the driver up through Lumen, Wi-Fi connected, no late frame.
- Not covered: a phone with a separate combo chip (the kernel then names no chip in the processor) runs the maker's
  program as before; none has been tried. Of Bluetooth, GPS and FM only the drivers' loading is seen, not their
  working.

### `wmt_launcher`: Lumen's own hand-over (2026-12-20)
The job, on `/dev/stpwmt`: set the transport, power the chip on once, and during that first power-on answer two
questions of the kernel, "which ROM patches" and "which patches", each with file names and addresses. The kernel keeps
the answers, so nothing has to stay running (its close does nothing; the maker's program itself told the kernel "I may
be killed").
- Sources: the open kernel side (`connectivity/common/common_main`: `wmt_dev.c`, `wmt_ctrl.c`, `wmt_ic_soc.c`, in a
  tree of a sister processor, not this phone's own); an open launcher for this chip family (`wmt-pyloader`) with the
  same calls and records; the maker's own values traced on the phone (`systrace --calls`: transport 0x23, power
  request 2).
- `connsys::feed` runs on a thread of init, about 1.3 s, most of it the chip's power-on. The files are picked from
  their own heads (the firmware version the kernel reports, the part or order each file names), not from a table of
  chips. Two files for one part are not guessed between: the answer is "fail" and the maker's program runs. The power
  request is read from the maker's command line in the vendor's script. The maker's feeder is the daemon the policy
  allows to write that node; it is held, and not run when Lumen's hand-over succeeded. Wi-Fi's service waits only
  until the hand-over is listening.
- Proof: 4 starts of 4, kernel log equal to the maker's run (the same three ROM patches at offsets 0x80000, 0x140000
  and 0, "patch dwn ok"), Wi-Fi connected, no late frame, no kernel question left unanswered. The fallback was run
  once on purpose: the maker's program started and the chip came up 4 s later.
- Not covered: the maker's program also wrote the firmware's versions into four properties (read on this phone only by
  itself and a factory-test tool) and could dump the chip's debug log; Lumen does neither. A chip reset after a
  firmware crash was not tried (by the kernel source it asks no new question). Phones with a separate combo chip keep
  the maker's programs.

### `wlan_assistant`: one write of Lumen's own (2026-12-20)
Source: LineageOS's open version (`android_hardware_mediatek/wlan/wlan_assistant`); the maker's own, traced on the
phone, does the same. Read the radio's calibration file (`WIFI` in the calibration folder, or the name a small file
gives), drop its 2 checksum bytes, write it behind the command `WR-BUF:NVRAM` to the Wi-Fi driver's control device,
report "ready".
- `connsys::calibrate` does that once, on a thread (2.6 ms), and init reports "ready". The helper is told from the
  policy (a daemon of the vendor's own, no HAL, allowed to write that node). A file that is no calibration (size not
  whole blocks), a name that leaves the folder or an unreadable address file is not sent: the maker's helper runs
  (tested on the PC only).
- Proof: 3 starts of 3, the kernel logs the same write (2060 bytes, 2048 taken), Wi-Fi connected, no late frame.
- Not covered: the maker's helper stays running to send the file again when it changes. Nothing on Lumen changes it
  today; if the calibration keeper is ever started, this must be revisited.

### `fuelgauged_nvram`: no longer started (2026-12-20)
The gauge's learned data is kept by `fuelgauged` itself. This program waits (35 s) for the calibration keeper
(`nvram_daemon`), then reads one factory value (the gauge's current-meter tuning) and hands it to the kernel. Lumen
does not run the keeper, so it logged "open fd failed / init failed" and ended on every start; the calibration folder
holds no gauge file either. It was the only program started for being named in the vendor's charging-only script, so
that rule is gone (D116: being started on Android is no reason). Proof: battery level and state the same before and
after, the failure lines gone, Wi-Fi connected, no late frame. Not covered: whether the gauge would be more exact with
that factory value.

### `nvram_daemon`, the calibration keeper: stays off (2026-12-20)
Read from its texts and one run by hand (2026-12-19: exit 0, reports ready, reads the Wi-Fi, Bluetooth and ADC
calibration files, writes only into the copy; `nvram`, `proinfo`, `nvdata` still read-only after it). It runs as root,
restores the calibration folder from the backup inside the `nvram` partition when files are missing, makes default
records (product info, Wi-Fi), hands one converter calibration to the kernel, and reports "ready". Nothing on Lumen
waits for that report any more, and the folder already holds its files (Wi-Fi, Bluetooth address, GPS). No rule read
from what the vendor ships picks it without also picking the modem's starter: both may write the same partitions and
files by the policy.

Known gap, untested: a phone whose calibration folder is empty (wiped) has no Wi-Fi calibration for Lumen to send; the
maker's helper then waits for a keeper that never comes, and Wi-Fi stays off. Restoring from the backup would need a
reader of the `nvram` partition's format, to be written only when such a phone is at hand.

With this the maker-program list is closed for the reference phone.
