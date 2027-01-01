# Audit 2026-12-27 (every system: does it do its work the simplest and fastest way, and is there a better one?)

Six readers went through every system, with the phone measured beside it. Each finding was checked in the code again
before a change. "Fixed" = proven, the row says how. "Built" = tested on the PC and running on the reference phone,
where the fault itself could not be brought about.

**Measured first.** Screen off: all of Lumen uses 2 ms of processor time a second. Screen on, untouched: shell 125 ms/s
(the moving sky), the maker's composer 86, sensors 29, init 11. Without a PIN, home shows 4.42 s after the kernel.
The kernel's load of 19 is 19 of the maker's kernel threads, asleep in a way the kernel counts.

| # | System | Finding | State |
|---|---|---|---|
| B1 | `vendorrc` `pathre.rs` | Each path ran through the full state machine for 1436 patterns: some 0.5 s of init's loop at every start. | Fixed: the fixed text at a pattern's ends is compared first. Shell starts 3.61 → 3.28 s, home 4.42 → 4.00 s |
| B2 | `init` main loop | All work handed over by other threads ran in one turn: the service managers' "ready" waited 1.03 s behind module loads. | Fixed: one piece of work a turn, a log line when something holds the loop over 50 ms. Managers ready at 2.04 s |
| B3 | `composer` `present.rs` | A composer that once draws the layer by the GPU keeps doing so, and later frames send it no picture: the screen freezes. | Built: the layer is asked for again after such a frame. No phone here does it: untested on one |
| B4 | `sm` | A binder number the kernel gives out again was not watched: a dead service stayed listed. | Built: held until its death, as `hwsm` does |
| B5 | `sensors`, shell | One failed reading ended the light for good; the shell could connect between `bind` and `listen` and not try again. | Built: an odd reading is skipped, a real error ends the service and init restarts it; the shell also watches the last step of the socket's making |
| B6 | `composer`, `screen` | The composer's "draw again" was not heard. | Built: the shell draws a new frame when asked. The reference phone's composer never asks |
| B7 | `screen` | Vsync callbacks ran 60 times a second on a still screen; only the wait beside an unchanged frame used them. | Fixed: callbacks off, the time comes from the last frame's own fence. Composer process 86 → 61 ms/s |
| B8 | `sensors` | 60 readings a second while the phone lies still; IIO opened three files a reading. | Fixed: 15 a second after 2 s of rest, 60 again once the light moves; IIO keeps its files open. 29 → 21 ms/s |
| B9 | `screen` dma-buf path | The last frame before a pause was never shown (fallback path, no composer). | Built: shown when nothing follows. The path runs on no phone here |
| B10 | `display` | A one-buffer fbdev was taken before mode setting with two. | Built: mode setting first when fbdev has one buffer |
| B11 | `wifid` | With the screen off, a new join or lease ran with the sleep filter on and the chip was not told the new address. Fits the silence seen 12-20. | Built: filter off, exchange, address set, filter on; also after a radio start |
| B12 | `wifid` | One failed DHCP left "joining" for good. | Built: tried again after 5 s, 10 s … 30 min; tests |
| B13 | `wifid`, `init` | A lease renewal that wakes the phone could fall asleep in the middle. | Built: held awake for the exchange |
| B14 | `wifid` | After a silent supplicant every answer was one off; a radio that did not start was not started again. | Fixed: late answers thrown away, a failed radio tried 6 times. Supplicant ended by hand on the phone: online 7 s later. A crashed one is noticed only at the next question (each sleep and wake asks) |
| B15 | `wifid` | A wrong-key report deleted a saved network; a typo replaced the good password. | Built: what was saved comes back |
| B16 | `appd` | The app on screen started with a worse memory score (900) than frozen ones (800): the kernel ended it first. | Built: 700, held to `life` by a test |
| B17 | `appd` | A local process that sends and never reads held appd; clients had no limit. | Built: only root and the shell are let in |
| B18 | shell, `appd` | After appd ended once, no app opened until the shell restarted. | Fixed: appd ended by hand on the phone, the shell had its list again 0.2 s later |
| B19 | `lumd` | The time limit before sign-in was per read: one byte every 7 s held a place and kept the phone awake. | Built: 8 s for everything said before sign-in |
| B20 | `appd` | A restarted appd left the old verity maps; an install checks and mounts twice. | Part: old maps are let go of at the start. The double check stays on purpose: it comes before anything changes |
| B21 | `appproto` | Each read cleared 64 KiB; a page is one packet a property. | Part: one buffer kept, 128 messages a frame. Open: many messages in one packet (protocol change; measure first) |
| B22 | shell switcher | A card two places away was new when the switcher opened and grew out of its home icon: painted whole in one frame. | Built: such a card has no icon mark and lies beside the screen. The late frames stayed: see B58 |
| B23 | shell lock | (a) Screen off and on within one turn: not locked; (b) a waiting "lock" can be replaced by another question; (c) the Wi-Fi mark on the lock screen opened its sheet. | Built: (a) and (c), and a finger held at screen off is let go of. (b) cannot happen: the loop takes the lock in the turn that sets it |
| B24 | shell | An app's 32 commits in a frame copied its whole tree 32 times. | Built: a commit ends the app's budget for that frame |
| B25 | shell | An installed, updated or removed app did not show while any app was kept open. | Built: taken when no window is open; apps kept out of sight are told their new places |
| B26 | shell | The battery (the maker's gauge) was read, and cards and city written, on the frame loop. | Built: on a thread of its own |
| B27 | shell | An app just put away rebuilds the home for 5 s; the loop woke every second for nothing; the clock was formatted every frame. | Part: the loop sleeps to the next minute or card change. An app put away still rebuilds the home while it saves (a few frames, none late) |
| B28 | `input` | A touch device that goes away left its finger down. | Built: its fingers lift with it |
| B29 | shell `main.rs` | One loop of 900 lines: deadlines, apps, pacing, kept files and the lock belong in units of their own. | Open: a rewrite, no fault behind it. To be done with the jobs (D139), which add to the same loop |
| B30 | `init` log socket | The maker's libraries wake init for each log line, nearly all thrown away. | Open, measured: init 7 ms/s in all with the screen on, nothing with it off. A slower reader would lose maker lines at start-up (the socket holds ten) |
| B31 | `init` services | A start that failed (no memory for a fork) was never tried again; one that never worked was tried without pause. | Built: waits as after a crash loop |
| B32 | `init` services | A service asked for while its last process was still ending was forgotten; one could start during the shutdown. | Built |
| B33 | `props` | One area of 128 KiB for all properties, silently lossy when full (a 2023 phone's files alone take 115); long `ro.*` refused; five property files of newer phones not read. | Built: 512 KiB (the empty part a hole in the file), long `ro.*`, the files |
| B34 | `vendorrc` `sepolicy.rs` | To find a driver's half, the label was looked up before the cheap questions, twice a service. | Fixed: cheap questions first, each asked once; a test holds it to the same answers |
| B35 | `init` firmware | The vendor's folders replaced the platform's: 262 corpus phones leave `/vendor/firmware` out. `/vendor/etc/ueventd.rc` was not read. | Built: both, tests |
| B36 | `init` firmware | A driver asking for firmware while the modules load waited until after the PIN. | Fixed: answered from when the partitions are mounted |
| B37 | `init` shutdown | Overlays with their writable half in /data (D114) kept /data in use at power-off: no clean end, key still loaded. | Built, test. Not seen on the phone: its kernel keeps no log of the shutdown |
| B38 | `init` PIN pad | With two thumbs, the second down before the first is up lost a digit. | Built, test |
| B39 | `init` hardening | A maker's script could set the kernel's switches back (three makers in the corpus do). | Built: refused and logged. A maker's program running as root still can |
| B40 | `init` device events | Lost events gave only a log line. | Built: the nodes are set from sysfs |
| B41 | `ui` | A colour changing with every frame was not shown until it stopped. | Fixed, test |
| B42 | `render` | The light rim of a second card could be drawn from a glass pane's points; textures of apps were freed at teardown. | Built |
| B43 | `render` | A shadow was counted 16 times too dear in the paint-ahead budget. | Built |
| B44 | `render` | Shared pages were never freed: a card that changes size took a new place each frame. | Fixed: a slot given back at the end of its shelf is used again, an empty page starts over, unused pages are freed; tests |
| B45 | `render` | Texture places in half precision: soft text possible on Mali, Adreno, Xclipse with tall screens. | Built: full precision in text and layers. No slower on the reference phone, whose chip computes them so anyway |
| B46 | `ui`, `text` | Texts are copied three times a build; the weight search is done again for each label. | Open, measured: the toolkit takes 1.0 ms of a frame on the phone, texts 7 % of a build (SPEED.md). Nothing to win that shows |
| B47 | `render` | The glyph atlas is 1024² on every screen; group versions are hashed several times a frame; full clears missing on own textures. | Open: no screen has filled the atlas; size it by the screen when one does |
| B48 | `init` start-up | The vendor's setup (0.27 s) ran after the PIN though it needs nothing from /data. | Fixed: runs beside the PIN screen; driver modules load on a thread too, in the scripts' order (test). Shell started 3.61 → 2.18 s, home 4.42 → 2.90 s after the kernel |
| B49 | `init` settled | Wi-Fi and sensors waited without an end for all of a maker's one-shots and helpers. Makers call daemons `oneshot` too, so that they are not started again: the Pixel 9's key store would have kept Wi-Fi off for good; 321 of 393 phones have such drivers. | Fixed, test: a program a manager asked for, or that registered a service, is not waited for. The rest holds for 30 s at most, then the log names it and Wi-Fi starts (Android waits for none; `wifid` retries a failed radio). Not done: each service waiting for its own driver only, as nothing on the phone says which that is |
| B50 | `init` managers | After a manager's crash, a HAL init started itself was not started again. | Built: ended and started again with their manager, as Android's do |
| B51 | `init` ueventd | The maker's `/sys` permission lines (on 391 of 393 phones) were skipped: a HAL as `system` may not write its light or sensor files. | Built (D144): lines for the drivers' own files are applied, not those open to every program or for a disk; tests, read on all 393 corpus phones. The reference phone has none of the lights its lines name |
| B52 | `init` properties | `persist.*` was lost at each start: a maker's daemon started as on day one. | Fixed (D145): `persist.vendor.*` is kept on the encrypted data; tests. On the phone the Wi-Fi driver's chip number survived a restart |
| B53 | `init` disk (fscrypt path) | The key went into one thread's keyring: services would not have it. | Built: made before the first thread. Never run: no phone here encrypts by file |
| B54 | `init` vendor, `apex` | A vendor without VNDK (Pixel 6, 9 on Android 15+) stopped the vendor's setup. The runtime and VNDK were also looked for only as unpacked folders of one exact name, which of the phones read only the reference phone has (a community system image). Of 9 stock phones with a full file list, 8 ship them packed, one under another name. | Built (D146): found by their manifests, packed or not; VNDK from its APEX, from `/system` folders (Android 8 to 10) or none. Pixel 6 and 9: all that their 1,543 driver programs and libraries name is in the vendor partition or the LLNDK list. Reference phone: same linker configuration and programs as before; packed test files with the makers' names activated (74 ms for three). Names and places checked against Android's source (linker of 8 to 11, `linkerconfig`, the VNDK's build rules); from it: driver folders `hw` and `egl`, a maker's additions to the VNDK, one namespace for Android 8's linker, which refuses the rest. Untested on: a phone with packed ones or without VNDK, the linkers of Android 8 to 10 |
| B60 | `init` vendor | Some LLNDK libraries lie in APEXes of their own (`libneuralnetworks.so`): a program that loads one does not start. On the Pixel 9 that is one, a modem helper (`modem_ml_svc_sit`). | Open: take that APEX in too when a program Lumen starts names it (with calls and mobile data) |
| B61 | `init` `may_register`, `want`; `vendorrc::sepolicy` | CRITICAL for other phones. An AIDL driver whose script has no `interface` line could not register and was not found when asked for: so on 189 of the 195 corpus phones with AIDL drivers (graphics allocator on 52, lights 40, key store 31, composer 5). The names of the vendor's own manager (`display.qservice`) had none at all. | Fixed (D147): the phone's policy says who may add a name, as in Android's `servicemanager` (AOSP `cmds/servicemanager/Access.cpp`); everything a normal boot would start for the name is started; a name in use is not replaced. `cargo run -p corpus` line `aidl`: of the names scripts leave out, 296 now have a server on the phones that carry their whole policy, 236 of them exactly one. Tests; the reference phone (HIDL only) starts as before. Never run on a phone with AIDL drivers. The corpus report now reads phones in parallel (54 s to 12 s) |
| B55 | `init` set-up mode | If the bridge ended in set-up mode the screen waited for ever. | Built: the bridge is started again while an image is waited for |
| B56 | `init` | Each device event wakes the loop; boot parameters were read again for each partition. | Part: boot parameters are read once. The wake for each event stays: init 7 ms/s in all |
| B57 | `screen` | A failed "vsync off" left the panel on; the whole screen is always reported as changed; a screenshot could read an unfinished frame. | Part: no vsync to turn off any more; a screenshot waits for its frame. The whole screen is still reported as changed: only panels with a memory of their own gain by less |
| B58 | shell switcher, `render` | 1 to 3 late frames of some 1150, all as the switcher opens. (1) The home's three glass panes were blurred again in each frame of its fade. (2) The first hidden layer in the queue (the quick panel's shade, as big as the screen) never fitted a frame, so nothing behind it was painted ahead. (3) A frame's room counted layers outside the damage too. (4) The names over the cards were not painted ahead. | Fixed: a fading page keeps its backdrops; smaller layers use the room the first leaves, which keeps the first call; only layers in the damage count; the names wait unseen. Reference phone: 0 late of 4,219 frames (before: 4 of 3,134, same gestures); tests in `render` and `shell` |
| B59 | `render` | A wash (one flat colour) as big as the screen was kept as a full texture: 4.3 MiB and some 8 ms of GPU time. | Fixed: kept in 4 x 4 texels, filled by a clear, painted once whatever its size. Reference phone: caches 25.9 → 21.6 MiB on the home, 46.4 → 42.1 at most; 0 late of 758 frames, quick panel and lock looked at; test |

**Not read:** the tools for developers (xtask, lum, corpus, probe, sim), the set-up from a PC (installer, bootimg,
fastboot, usbhost) and the signature code (crypto, imgsig, modlist).

# Audit 2026-12-20 (the code itself: what it does, and whether it can be better)

Done after the maker-program work (D116): the core systems' code was read, the firmware-related code most closely, and
what was worth fixing was fixed and proven. Older audits follow below. "Phone" = the reference phone.

## Read so far, system by system
| System | Read | Result |
|---|---|---|
| init: start-up, loop, hand-over between threads (`main.rs`) | whole | 4 fixed (A1–A4) |
| init: stand-ins for maker programs (`standin.rs`, `connsys.rs`) | whole | 1 reshaped (A5), 3 fixed earlier |
| init: firmware requests, device events (`vendor.rs`, `devnodes.rs`) | whole | 3 fixed (A1, A6, A7) |
| init: the maker's start-up scripts (`vendorboot.rs`) | whole | 3 fixed (A8–A10) |
| init: property socket, log socket (`propsvc.rs`, `logsink.rs`) | whole | 1 fixed (A11); log socket sound |
| init: supervisor (`services.rs`) | start, holds, driver halves | 2 fixed (A9, A12); rest open (O1) |
| property area (`props`) | whole | 2 fixed (A13, A14) |
| `lsys` (kernel calls) | panic sites, path calls, plain-file opens | 2 fixed (A15, A16); 96 unsafe blocks open (O2) |
| device-mapper (`dm`), battery, crypto wrapper | whole | no fault found; now under the no-panic lints |
| display: framebuffer backend (`display/fbdev.rs`) | whole | 1 fixed (A17) |
| drawing (`render`, `ui`, `text`), start-up light (`glow`) | panic sites | under the lints (A34–A36) |
| input (`input`) | event reading | no fault found; made panic-free by type (A18) |
| thermal table (`power/thermal_table.rs`) | whole | 1 fixed (A19); reader sound |
| vendor policy reader, script reader (`vendorrc`) | policy capabilities, mount table | 1 fixed (A10) |
| PIN: key guard, service after boot, wrong-PIN count (`pinkey`, `keyguard.rs`) | whole | 1 fixed (A21) |
| Wi-Fi daemon (`wifid`): DHCP, DNS, supplicant control, netlink | whole | 3 fixed (A22–A24) |
| bridge (`lumd`, `lumproto`, `lumlink`) | session start, sign-in, the new network path | built new (D62 (3)) |
| service managers, composer, app daemon, ION | every index, unwrap and unchecked sum | no fault found (S1) |

## Fixed
- **A1 (D117)** Init answered the kernel's firmware requests on the loop that ran the maker's start-up steps, so a
  driver loaded there waited up to 60 s a file. Device events and firmware requests now have a thread. Seen on the
  phone.
- **A2** A panic in init is a kernel panic. Init and the crates it links (`lsys`, `props`, `dm`, `display`, `input`,
  `battery`, `crypto`) are now under the lints against indexing, slicing and unwrap; 60 spots rewritten. See A34, A36.
- **A3** The battery (the maker's gauge driver) was read on the loop. Now on a thread.
- **A4** Three copies of "send work to the loop and wake it" became one (`post`).
- **A5** Three near-copies of the stand-in flow became one table and path (`standin.rs`), with tests. The hold no
  longer depends on the order a script names its programs in.
- **A6** Firmware files were read whole into init's memory, unbounded. Now handed over piece by piece; a failed
  hand-over ends the request. Test only: the phone's kernel loads its files itself.
- **A7** A firmware name could lead to a pipe or device and hold the thread for good. Only plain files are taken;
  names that are absolute, empty or have a `..` part are refused. Test.
- **A8** A pipe as target of `write` or `copy` held init for good. The open no longer waits, pipes and sockets are
  refused, `copy` takes plain files up to 16 MiB. Test with a real pipe.
- **A9** A script entry or link could have started an Android program (against D63). The resolved path must be a file
  on the maker's own partitions that the kernel runs itself. Test. Phone: same programs run, none refused.
- **A10** A mount place from the maker's table could add options to a mount. Names with `,` `:` `=` `\` are refused.
  Test.
- **A11** A process connecting without pause to the property socket held the loop. Now at most 32 a turn.
- **A12** A stand-in's hold could wait forever for a device the kernel lacks. Now held only once it is announced.
- **A13** Init trusted offsets in the shared property file, which a maker's root program could damage (kernel panic or
  endless loop). Init's truth is now a private copy; the shared file is only written. Tests with damaged files.
- **A14** A failed property add left half-made entries linked. It now takes back what it made. Test.
- **A15** A NUL byte in a path (mount table, scripts, power socket) panicked `lsys`. Now an error.
- **A16** Files a maker's program could have replaced are opened only as plain files, with a size bound (`open_plain`,
  `read_plain`).
- **A17** The framebuffer backend could place a buffer past the mapped memory: a panic in init's splash. Each buffer
  must now end inside it; if not one frame fits, the next backend is tried. Test. Phone: 3 buffers as before.
- **A18** Input events are parsed from a fixed-size array, so no place in an event can be missing.
- **A19** The thermal table was written into the maker's driver on init's loop. Now on a thread.
- **A20** The virtual phone's splash gave up when the card came before its panel. It now waits for the kernel's hotplug
  event, within the same limit.
- **A21** A changed PIN record could ask for 1 GiB: a kernel panic at every start. The limit is now what Lumen writes
  (128 MiB), and the memory is asked for, not assumed.
- **A22** Any DHCP lease was taken. Now skipped: address 0.0.0.0, loopback or multicast, an empty mask, a router that
  is no host. Tests.
- **A23** A lease of a few seconds kept the Wi-Fi daemon asking without pause. Renewal is never sooner than 60 s.
- **A24** The DNS question's id was the process id, so answers could be forged blind. Now random, and an answer must
  repeat the question byte for byte. Tests. The daemon is under the no-panic lints.
- **A25** A link in place of a calibration folder could lead init to another file. The path is walked folder by folder
  without links (`lsys::open_plain_under`). Test.
- **A26 (D119)** A program that ended 5 times in 60 s stayed stopped until the next start. Now started again after a
  wait that doubles from 1 s to 60 s, logged. Tests.
- **A27** A screenshot narrower than the asked scale factor could end the bridge. The factor gives way; the bridge is
  under the no-panic lints; set-up mode lets any computer in at the USB port only. Tests.
- **A28** A Wi-Fi session stopped when the phone slept. A network session now holds it awake (`lsys::event::Awake`), and
  keep-alive drops a vanished computer. Phone: no sleep attempt during a read, three 32 MiB reads complete.
- **A29** A partition write streamed straight in, so a lost link left it half new. The `flash` service takes the whole
  image into memory, checks length and SHA-256, then writes, syncs and reads back. `lum flash` uses it up to 96 MiB.
  Tests. Phone, over Wi-Fi: `boot` written and read back in 7.6 s, and started from.
- **A30** A maker's service named as one of Lumen's was taken for it. Now looked up among the maker's only.
- **A31** A pipe at a script's `writepid` path held init for ever. Opened without waiting, plain files only. Test.
- **A32** A glyph of absurd size overflowed its bitmap's sums (not reachable from an app: the shell clamps sizes). The
  sums now stop at the number range and such a glyph is not drawn. Test.

## Read and found sound
- S1 Service managers (`hwsm`, `sm`), composer, app daemon, ION helper: every flagged index, `expect` and unchecked sum
  is guarded by a check just before, or by the binder call's contract (a two-way call has a reply).
- S2 Wi-Fi daemon: packets parsed with checked reads. A network's name goes to the supplicant as hex, a password only
  as 8 to 63 plain characters, so neither can add a command. Only root, the daemon's user and the shell may ask it.
- S3 PIN service: one request at a time; the wait after wrong PINs is init's; the count is written before the check; the
  key is erased at the 20th.
- S4 Boot-image reader (`bootimg`, on the computer only: installer, xtask, corpus): every part of a phone's image is cut
  with a checked range. Index spots are only in the packers and header writer, on our own buffers.
- S5 Shell and composer: an app's buffer number is checked against what the app holds. The composer's `expect` rests on
  the binder rule of S1. The rest index Lumen's own tables.
- S6 Partition-table and verified-boot readers (`lp`, `avb`), disk-key reader and header code in init: no unchecked sum
  on a number from the disk; a zero group size is refused before it divides.
- S7 `text`: the rasteriser clamps every edge onto its bitmap (at most 4096 x 4096, two spare cells at the right).
  Shaping indexes its own lists. The font is Lumen's, from the signed image, not an app's.
- S8 Drawing (`render`, `ui`), read in part: numbers an app can steer (layer size, count of glows, glyph's place in the
  atlas) are bounded before the index. The other 70 index and `expect` spots rest on the crates' own bookkeeping and
  were not each proven. (A35 later put both under the lints.)
- S9 `lsys`, calls into the kernel and the C library (O2): every declaration checked against the real layout; no file
  descriptor can be planted in init; shared-memory slices are used only where this process writes, or for one copy.
  Five 32-bit literals passed to variadic calls were made whole words (no fault seen).
- S10 Sandbox (`lsys/sandbox.rs`) and kernel-crypto socket code (closes O2). A call from another instruction set ends
  the thread; `clone` runs only without namespace flags and, for all but the app daemon, only to make a thread;
  unlisted calls trap. The base list is 24 calls, an app gets 17 more (its connection and files under its own handles):
  no socket, ioctl, ptrace, mount, unshare or clone3. The order on entry (bounding set, user, no-new-privileges, filter
  last) is right. The crypto code sends one message and refuses a short answer.
- S11 App client library (`lumenc`, inside an app): the shell's buffer number is checked before it indexes. A fence that
  never signals would hold that app alone.
- A33 (was O6) `probe hal`, a dev tool, wrote the property area itself, which init no longer sees since A13. It now asks
  init's property socket. Not run on the phone: it starts a second hwbinder manager beside the running one.
- S12 `glow` (start-up light, inside init): no unsafe code; every framebuffer access is a checked range clipped to the
  screen. Position sums could wrap only at absurd sizes, and the checked range then refuses them.
- S13 `binder` (speaks to the maker's programs; no-panic and no-plain-arithmetic lints since 12-13), its unsafe code: a
  call's bytes are read where the kernel says they lie, until the buffer is freed; a shared queue's counters are read
  once and checked against the ring's size. Known limit, kept: a queue whose memory is shorter than its description
  faults the reader, and the makers' kind of memory reports no length to check. The only such queue Lumen opens is the
  maker's composer's, which the shell depends on in any case.
- A34 (half of O3) `glow` is under the no-panic lints. Host, 720×1600, 400 frames: same pixels and time as before (base
  11.3 ms, light and ring 3.11 ms a frame).
- A35 (was O9) `render` and `ui` are under the no-panic lints; a cache, page or view not found is skipped for that
  frame. The damage merge keeps its original order of work: a first rewrite cost 55 % at 5000 layers (scenebench, host:
  263 to 412 µs; kept order 258 to 301 µs, as before). Phone: scenebench as recorded (5000 layers: 4.1 and 5.5 ms; 1000:
  0.43 ms); Settings and Phone health used by touch with one shell process throughout. Tests.
- A36 (was O3) `text` (in init's PIN screen and the shell) is under the no-panic lints. Host
  (`cargo run --release -p text --example textbench`): identical output, layout 69–72 µs a paragraph (80–85 before),
  rasterizing 35.6–36.0 ms (36.1–37.3 before). Phone: starts, text drawn as before. Tests.
- S14 Installer (`installer`, `usbhost`; on the computer, read 12-20): no index, unwrap or plain arithmetic on what a
  device sends; the bootloader's words come through `fastboot` (bounded, no control characters, strict lints since
  F48). Only `init_boot`/`boot` (with a slot letter) can be the target, and a bootloader cannot steer a write out of the
  kept-image folder. The ramdisk is read once and its signature checked on that copy before the phone is asked anything.
  One fix: the phone's answer to `programs` could carry terminal escape sequences; now cut to text and line breaks
  (test). Known limit, kept: a bootloader that tells no serial number shares the kept-image folder with other phones of
  its model; every one asked so far tells one.

## Open (found, not fixed yet)
- **O8 Wi-Fi and sleep (decided: D120, task W2; first part built, see the task).** With the screen off and no cable,
  every broadcast wakes the phone, because the Wi-Fi driver is not told what may wake it. The link is lost and joined
  again around those sleeps (measured: 41 sleeps in 100 s, 3 joins), which costs battery and reach. Needs: wake only for
  packets to this phone (the kernel's wake-on-wireless interface first, a maker's driver command where a phone has only
  that), and the lease clock counted across sleep. Until then a debug image stays awake while its network bridge
  listens.
- O5 A wiped calibration folder (read again 12-20). Init's calibration step fails with the reason in the log, the start
  goes on, and the maker's helper starts in its place. That helper waits for the maker's calibration keeper, which Lumen
  never runs (it writes partitions Lumen must not write). Nothing hangs, but Wi-Fi stays without calibration on such a
  phone. The cure would be reading the factory copy from the read-only backup partition. It cannot be proven on the
  reference phone (its calibration folder may not be wiped), so it is left open; not a start-up fault.

# Audit 2026-12-18 (whole project: is this the right way to an open, secure OS for every phone?)

Read: every doc, all 89 decisions, the workspace and build, and the code that decides safety and reach (init, lsys
sandbox, appd launch, crypto/pinkey/imgsig, userdata, storage, bootimg, the display/screen split, wifid's network
readers, the shell's app limits). `cargo xtask check`: ok (411 tests). Not re-read: what the 12-13 audit covered line by
line. The lens: **AI will find and exploit bugs at scale; Lumen is meant to be the defence**, with new, working
technology.

## Verdict
The base is sound; keep it: memory-safe code with 4 pinned outside crates in what ships (libcrux ×3, argon2), readers
that cannot panic on input, an app sandbox tighter than Android's (about 40 system calls, no `ioctl`, no sockets,
nothing reachable by name), a daemon per uid with a measured system-call list, hybrid post-quantum signatures on images
and apps, and decisions that are written down and kept.

The weak point is the distance between the two promises and the proof. "Every phone" and "secure" are both true today on
one 2018 MediaTek phone with an unlocked bootloader and no TEE. The paths most phones need are decided but not built,
and only the reference phone tests the generic code. The first bug below sat in shared code for a week because no second
kind of phone ever ran it.

## Fixed in this audit
"Reference phone" means seen there; what ran only in host tests or on the virtual phone says so.

| # | Where | What was wrong | Fix, proof, what is open |
|---|-------|----------------|-----|
| F24 | `init/storage.rs` | On phones with two slots (most since 2019) both slots were mounted, at `/vendor_a` and `/vendor_b`: `/vendor` never existed, so no vendor script, linker path or HAL was found. `metadata_slot_count - 1` was unchecked. | `mount_name`: the booted slot's partitions mount at the plain name, the other slot's are left alone; slotted or not is read from `super`. Host test; **not proven on a two-slot phone** (none here). |
| F25 | `pinkey`, `init/userdata.rs`, `pinscreen` (S12) | With no chip-key engine the disk key was stored as it is. | D56 built: `PinGuard` (header guard 3) wraps the key under the PIN alone, Argon2id 3 passes over 1/16 of RAM (wiped after). The boot asks every phone to choose a PIN; a chip key that appears later takes over at the next right PIN; the PIN screen says how fast a copy could be guessed. Host tests; the reference phone's chip-key path still opens /data at try 1. **The PIN-only path has run on no phone** (it needs one without `lumen_hacc`). |
| F26 | `pinproto`, `init/keyguard.rs`, `services.rs`, `shell` (FL1) | The lock lived in the shell's memory: a shell that ended came back open. | init holds the lock: locked from power-on, on `lock` (screen off) and whenever the shell ends; only a right `check` opens it. While locked init answers only `check`, `state`, `lock`. No answer reads as locked. Host tests; reference phone: a shell ended by a signal comes back at the lock screen. |
| F27 | `init/harden.rs` (S16) | No kernel hardening switch was set. | Set first thing at boot, each with the attacker it stops; missing ones are named in the log, refused ones are errors. Reference phone: 15 set (kptr 2, dmesg 1, perf 3, user namespaces 0, mmap_rnd_bits 24); not in its kernel: `net/core/bpf_jit_harden`, `kernel/unprivileged_userns_clone`, `kernel/kexec_load_disabled`, `kernel/yama/ptrace_scope`. Open: `modules_disabled=1` needs init to know that every module is loaded (vendor Wi-Fi drivers load late). |
| F28 | `lsys/sandbox.rs`, `init/services.rs`, `appd/launch.rs` (S17 (1), (3)) | `clone` ran with any flags; apps had no limits. | Any namespace flag traps; all but appd may only make threads. Apps start with no core dump, 256 threads, 1024 descriptors (hard) and `oom_score_adj` 900. Seen on the reference phone. Open: (2) the kernel refuses `pivot_root` while the root is the ramdisk's rootfs, so an app's root stays a chroot in its own mount namespace until the root moves (U3); memory budgets come with the life cycle (D96); (4) W^X argument checks. |
| F29 | `ext4fmt/image.rs` `check`, `appd/image.rs` (S27, D95) | The kernel mounted an ext4 image a stranger made. | Before every mount appd proves, through the verity map, that the image is exactly what `ext4fmt` writes: the tree is read strictly, then every block the kernel interprets is made again and compared. Tests: every single-byte change of such a block and every other shape is refused without a panic. Reference phone: the 7 apps pass and start. Not read: file contents, unused blocks. Open: a hostile `.lum` was tested on the host only. |
| F30 | `appproto/conn.rs` `send_now`, `shell/main.rs` (FL2 (a)) | A blocking send to an app could hold the shell for good. | The shell never waits when it sends; an app whose queue is full or gone is closed at the next frame. Test; reference phone: normal apps as before. Open: the deaf-app path has not run on a phone. |
| F31 | `crypto`, `pinkey`, `init/userdata.rs` (S13) | The PIN wrap was a construction of our own, the wrapped key unauthenticated. | `pinkey` blob version 2 from verified, pinned libcrux parts: HKDF-SHA-256 for the chain and wrapping key, ChaCha20-Poly1305 with the blob's header and salt as associated data. Version 1 is read and renewed at the next right PIN; a new wrap is proven to open before a header is written. Tests with the RFC 5869 and RFC 8439 vectors. Reference phone: renewed, opens in 1.79 s as before. Open (a decision, UX against RFC shape): with the chip key Argon2id is still 1 pass over 1/16 of RAM (the chip chain is the cost there); without it 3. |
| F32 | `shell` `dev` feature, `xtask` (S29) | Test options were live in the shell that ships. | Without `dev` the shell refuses every option; dev images build it with `dev`. Checked on the PC. The code behind the options is still compiled in; it leaves with the dev harness of D97. |
| F33 | 16 parser crates (S22) | "Total on input" was held by reading the code. | `indexing_slicing`, `unwrap_used`, `expect_used`, `arithmetic_side_effects` are compile errors (tests exempt) in appproto, lumproto, lumfile, avb, vintf, imgsig, wifiproto, shotproto, pinproto, pinkey, lumicon, lp, apex, binder, vendorrc, ext4fmt; about 440 places rewritten, app images byte-identical. Not under it: props' writer and dm (they build our own buffers), and the daemons that call these crates. |
| F34 | `shell/appdlink.rs`, `shell/budget.rs`, `shell/main.rs` (FL2 (b)(c)) | An app that sends without pause starved frames and grew the shell's memory; the shell waited for appd inside its frame loop. | (b) 32 messages per app per frame; the rest waits in the app's own socket. (c) Questions to appd never wait, answers are events in order; an app that started after its window closed is stopped. Tests; reference phone: Calculator starts through appd in 17 ms. Not run on a phone: a flooding app, a slow appd (no hostile test app yet). |
| F35 | `shell/main.rs` `Sources`, `shell/appdlink.rs`, `lsys/question.rs`, `input` `fd()`, `init/services.rs` (FL3) | The shell had a thread per source and guessed with two counters whether input was on its way before suspend. | One epoll wait for everything. The shell holds CAP_BLOCK_SUSPEND, so the kernel keeps the phone awake until an input event is handled (EPOLLWAKEUP). One thread stays: the suspend handshake, because `wakeup_count` cannot be polled (plus the writer of a screenshot, and dev/PC glue). Reference phone: touch, apps, PIN; slept 8.593 s, woken by the power key, screen on 0.4 s after resume. Sleep can be tested from `boot` only: started from `recovery`, the MediaTek USB driver keeps `USB suspend lock` even with the cable out. Not run: a Wi-Fi scan from the screen. |
| F36 | `tools/corpus` (dev tool), `vendorrc` `Scripts::load_in`, `Names::under`, `ueventd::Rules::load_in`, `fstab::find_in` (U1 step 1) | "All phones" had no proof beyond one phone. | `cargo run -p corpus`: each phone folder in `.private/corpus` is read by the phone's own readers; each line is ok, GAP (with the audit item) or absent. Not covered: the linker config and init's script commands (they live in the init binary). More phones: F40. |
| F37 | `bootimg/gki.rs` (U3 step 1) | Boot image header v3/v4, `init_boot` and `vendor_boot` (every phone from 2021 on) could not be read. | Total readers for kernel, ramdisk, signature, vendor ramdisks, DTB, bootconfig. Tests on made-up images, cut ones and wild size fields included. Building and loading: F41, F42. |
| F38 | `vendorrc/ids.rs`, `init/storage.rs` `super_node`/`partition_node`/`mount_name`, `props/boot.rs`, `lp` `slot_suffixed` (found by the corpus) | Pixel 1: `oem_2901` and `net_bt_stack` unknown (a service and two device rules lost). Pixel 3: the table is on `system_<slot>`, not `super`, with block devices named without the slot: nothing would mount. Pixel 6: Android 16's new ids missing. | `oem_<id>` (vendor ranges only), `net_bt_stack`, `cros_ec`, `mmd`, `virtualmachine` known; the table's partition and slot come from the bootloader (`super_partition`); names that are not plain partition names are refused. Tests and corpus. Host only: none of these phones is here to boot. |
| F39 | `crates/hardware/modlist` (U3 step 2), `vendorrc/script.rs` `logical_lines` (found by the corpus) | Nothing worked out which kernel modules a GKI phone loads, or in what order. Pixel 9: a quoted script value over several lines was cut at the first and the rest read as commands. | `modlist::plan`: Android's first-stage rules over `modules.load/dep/softdep/blocklist/options`; loops and endless chains end. Quoted values stay whole. Corpus: Pixel 3 15 modules, Pixel 6 312, every file found. Loading: F42. |
| F40 | `tools/corpus/fetch.sh`, `unpack.sh`, `init/vendorboot.rs` fstab names (U1 step 2) | The corpus had one maker. | 14 phones: the reference phone; Pixel 1, 3, 6, 9 (Google's factory images, whole); Samsung A52 (Qualcomm) and A21s (Exynos), Poco F1, Fairphone 5, Nothing Phone (2), OnePlus 8T, Sony Xperia 1 V, Realme and Motorola on Unisoc (public dump archive: config files and boot images only, no `super` or vbmeta). init tries the bootloader's `fstab_suffix` before the hardware names (Samsung, Fairphone: `fstab.default`). All 14 read, 15 gaps left then (boot image format on 5 phones, no `super` on Pixel 1, a compiled-in group on 3). Hardware name and fstab suffix of archive phones are set by hand in `phone.txt` where the boot image lacks them (what their bootloaders pass is assumed). This is reading, not booting: only the reference phone has run Lumen. |
| F41 | `bootimg/gki.rs` `with_ramdisk`/`Packing`, `lz4.rs`, `lz.rs`, `gzip.rs` `pack`, `cpio.rs` `entries`, `xtask image` (U3 step 3) | No v3/v4 image could be built; the ramdisk was always a plain archive. | Lumen's ramdisk goes into the phone's own `boot` or `init_boot`, packed as that phone's ramdisks are (v0-v2: plain when it fits). Own LZ4 and gzip packers. Built and read back for all 14 phones. Virtual phone: a plain or gzip ramdisk behind an LZ4 vendor ramdisk panics the kernel (`Decoding failed`); LZ4 starts. |
| F42 | `init/kmods.rs`, `modlist` `first_stage_folders`, `init/storage.rs` wait, `devnodes::wait_for_any` (U3 step 4) | Init loaded no vendor module and looked for `super` once, at once. | Ramdisk modules load before storage by Android's first-stage rules, the `*_dlkm` lists after; storage waits for the partition's uevent (10 s bound), then takes the whole disk from sysfs. Virtual phone (`cargo xtask virt`, Google's 6.6 kernel): 147 modules, 0 failed; a late USB disk appeared after 1047 ms and mounted. Reference phone as before (storage 37 ms). Not run: a real GKI phone. Script `modprobe` lines: V5. |
| F43 | `init/storage.rs` `PLAIN`/`mount_at` (U2) | A phone without `super` got nothing mounted. | Plain `system`, `vendor`, `odm`, `product`, `system_ext` of the booted slot by name, verity pins the same way. Virtual phone only; no real phone of that layout has run. |
| F44 | `vendorrc/ids.rs` `private` (U8, D100) | A name the phone states no id for lost its rule or group. | A private id from 4000-4999, from the name alone, never one a file gives another name; logged. `system_ext` and `product` passwd/group files are read too. Tests; corpus: `aoad` (Pixel 6, 9) and `bridge_rw` (A21s) resolved. |
| F45 | `bootimg/kernel.rs` (U9), `lz4` frames + xxHash32 | Phones with two slots from before Android 10: the bootloader's `skip_initramfs` makes the kernel leave the ramdisk unread. | The word is renamed in the kernel copy of Lumen's image (raw and LZ4-packed kernels). Profile key `boot.skip_initramfs`. Tests; on Pixel 1's kernel 4 bytes differ. Not booted. gzip-packed kernels: open (U9). |
| F46 | `xtask` `build_as` strip (U10) | The shell went into the ramdisk with 8.6 MiB of debug data; the image did not fit Pixel 1 and Galaxy A21s. | Debug data stripped from every phone program: ramdisk 15.2 -> 7.4 MiB; fits all 14 (A21s through gzip: 35258K of 36864K). Reference phone: the stripped shell starts. |
| F47 | `props/boot.rs` `boot_devices`, `init/devnodes.rs` `on_boot_device` | Any disk's partition got a by-name link: a card or USB disk with a partition named `vendor` or `userdata` could stand in for the phone's own (attacker: phone in hand, prepared card). | Links only for partitions on the controllers the bootloader names (`androidboot.boot_devices`). Virtual phone: a USB disk with the same names, seen first, is not used. Reference phone: 37 links as before. Seen, not explained: storage took 47-49 ms in these runs against 37 ms earlier that day. Open: phones whose bootloader names nothing (before Android 10) still take any disk. |
| F48 | `tools/fastboot`, `tools/installer` (`lumen-install check`), `tools/usbhost` (D102 step 1) | Lumen had no way to talk to a bootloader. | Own fastboot client (replies are foreign bytes: bounded, never a panic) and the installer's read-only step: model, lock state, slot, sizes of `boot`/`init_boot`/`recovery`. Reference phone: `k62v1_64_bsp`, unlocked, one slot, boot and recovery 32 MiB. MediaTek's bootloader writes sizes in hex without `0x`. Open: no other phone's bootloader has been asked; Linux only. |
| F49 | `display/kms.rs`, `init/devnodes.rs` `open_display` (U4) | On kernels without fbdev (Google's generic kernel) init could draw nothing: no splash, no boot PIN screen. | A mode-setting backend with dumb buffers behind the same `Display` trait; connector, mode and CRTC read from the driver. Init's screens wait for the display's uevent (10 s bound). Virtual phone: `/dev/dri/card0` after 488 ms, first splash frame on kms at 720x1560. Reference phone: fbdev as before. Open: see U4. |
| F50 | `xtask phone`, AGENTS.md | Testing a phone's firmware took three hand steps and a hand-written description. | `cargo xtask phone add <id> <factory.zip>` unpacks, describes from the phone's own files and reports as issue text; AGENTS.md tells AI tools how. `add` was not run again with a fresh factory image since its scripts were last used. |
| F51 | `bootimg/phone.rs` | The phone's image was built in three places, each with its own copy of the steps. | One routine, `phone::image`, for every header version; used by `xtask image`, the firmware check and the installer. Output identical before and after for 15 phones; the reference phone's image byte for byte. |
| F52 | init try mode (D102): `main.rs` `settings`/`try_mode`, `devnodes.rs` `lock`, `userdata.rs` gate | Lumen formats a data partition without a Lumen header once a PIN is chosen: a `try` would erase its owner's data. | Every hardware block device read-only in the kernel (BLKROSET, read back with BLKROGET); one gate before all three paths to the data partition; /data in memory; a time limit that cannot be turned off. The installer's file can only turn try mode on and shorten the limit. Virtual phone: 6 of 6 devices locked, disk identical after. Reference phone (`recovery`): 41 locked, shell at 4.1 s, restart at 150 s, data opened after. Not stopped: raw storage commands of a maker's program (RPMB, SCSI pass-through). Not run on a phone holding Android data. From the test slot the try image came back after its restart (the restart flag is cleared only by a write): left through the bootloader. |
| F53 | `installer` `try` (D102), `imgsig::RAMDISK_CONTEXT`, `xtask image --try` | No way to start Lumen on a phone without writing it. | `lumen-install try`: the ramdisk's hybrid signature is checked first (its own context), the image built on the PC from the phone's own boot image and sent to memory. Settings go before the signed archive: cut short, there is no init. Refuses a locked bootloader, the recovery's fastboot, an image over the download limit, and models seen not to start from memory. Reference phone: its bootloader took the image and started the installed system instead (`boot_from_memory = "no"` in its profile). **Starting from memory is proven on no real phone** (U13). |
| F54 | `usbhost::open`, `lum` `greet`, `lumproto` nonce, `lumd` `Out.current`, `lumd` `cat`, `lumd` `usb::State` (U11) | "The bridge goes deaf", three causes. (1) Every open by `lum` cleared the endpoints; with a reply still queued, the phone's USB controller lost it and `lumd` waited for ever. (2) `lumd` read a file whole into memory: one `cat /dev/zero` took 1.4 GB in a second, and after a few the phone restarted (that memory ran out is not read from a log). (3) `lumd` cleared "link up" itself after a session died and could erase a newer one. | (1) No endpoint reset; `lum` greets with a nonce and asks again (4 tries of 1.5 s). An earlier session's stream stops at its next frame. (2) `cat` sends one frame at a time and stops with the session. (3) "Link up" events are counted. Tests. Reference phone: before (2) it restarted after 56, 101 and 16 kills of `lum`; after, 700 kills in 200 s, every next request answered (97 after one retry). |
| F55 | `init` `storage::Pins`, `avb::Hashtree::fits`, `bootimg::phone::phone_archive`, `xtask image --phone-values` (U14, D104 step 1) | The dm-verity values of the maker's partitions were only in the signed ramdisk, so an image fitted one phone; whether a partition was still the factory's was judged on the PC. | Init also reads `verity=` lines from the installer's part before the signed archive (plain values only; the signed file wins) and judges on the phone: a replaced partition is mounted unverified and the log says so. Reference phone: `product` and `vendor` under verity, `system` (replaced) named as such. Open: the restart-flag partition's name and kernel modules are still per-phone in the signed part. |
| F56 | `avb::Hashtree::build`, `init` `storage` (`PROGRAMS`), `xtask image --split`, `xtask virt` (U10, D103 step 1) | All of Lumen sat in the ramdisk (7.4 MiB), more than some boot partitions can take. | `/lumen/bin` can be one read-only ext4 image with a hash tree (`lumen-system.img`); its root is in the signed pin file. Init opens a partition named `lumen` only through dm-verity with that root, never on the installer's values. Ramdisk with the split: 2.6 MiB. Tree and root equal `veritysetup format`'s. Virtual phone: mounted; refused with one tree byte changed. Not tested here: a changed data block, which the kernel refuses at read time. Set-up: F58; no `super`: F61. |
| F57 | `lp::add_partition` (D105 step 1) | Lumen could only read the table of logical partitions in `super`. | Edits the table's bytes (unknown fields kept), adds one read-only partition on sectors no slot uses, in every metadata slot, and returns what to write where; it writes nothing itself. Tests: power lost at any point leaves a table that reads. Real tables: the reference phone's and Pixel 3, 6, 9 (`super_empty.img`, versions 10.0 and 10.2); also read by `lpunpack.py --info`. Open: only 4 of 15 corpus phones ship a table to test with. |
| F58 | `init` `setup`, `storage::setup_node`, `lumd` `setup` (`--setup`, service `system-image`), `lum setup` (D105 step 2, D103) | Nothing made or filled a phone's programs partition. | Set-up mode, when the phone does not hold the signed programs image: init adds the partition, maps a writable device of exactly its sectors and waits; the bridge takes only the image, and keeps it when the tree built from what was read back has the signed root. Init then opens it through dm-verity. Never in try mode. Reference phone (`recovery`, dev build): added (592 bytes of the table area changed), tampered and wrong-size files refused, the right one mounted. Open: phones without `super` need D107 (F61) or a partition named `lumen`. |
| F59 | `init` `pinscreen` (welcome), `userdata` first-start mark, `pinproto` (`first-start`, `welcomed`), `shell` `system::FirstStart` (D106) | A new phone went straight to "Choose a PIN" with no word of what Lumen is or why. | First start, once: a welcome before the PIN, then the shell's Wi-Fi page (can be skipped) and "ready". A mark on the data partition says it is still due; never over a locked phone. Reference phone: gone through with an erased data partition. Open: joining a network from the first-start page was not tried (the list is Settings' own); the shell's pages do not draw the light of init's screens; one phone only. |
| F60 | `lumlink`, `lumen-install programs`, `lp::add_partition` (resize), `xtask image --release` (shell), `lumd` set-up receiver (D105 step 3, S29, D90) | (1) Only the developer tool `lum` could send the programs image. (2) A programs partition too small for a newer image was refused. (3) A `--release` image carried the development shell. (4) The set-up receiver made and read input devices. | (1) One library for the PC's side, used by `lum` and `lumen-install programs --image FILE`. (2) A one-piece partition gets a larger run in every slot; one in pieces is refused. (3) `xtask image --release` refuses the development shell. (4) Not in a release image. Reference phone, release-type image: grown 13488 -> 13504 sectors; `lum info`, `run`, `pull`, `reboot` refused; the right image proven. Open: a wrong image of the right size went to the dev bridge only (same code); a partition that must move was tested on the PC only; one phone. |
| F61 | `init` `storage` (`PROGRAMS_RESERVE`, `reserve_start`, `data_reserve`, `data_end`), `userdata` (payload end, `look`), `xtask virt` (D107, U10) | A phone without `super` had no place for Lumen's programs (D103 named the maker's `system`, which the drivers need). | The last 64 MiB of the data partition hold the image, opened through dm-verity with the signed root. Set-up may write there only when no Lumen data reaches into it and the data header reads. New data partitions end before it; Lumen's erase leaves it. Virtual phone: mounts; with nothing there set-up waits and the disk is unchanged. Open: no real phone without `super`; receiving the image into the reserve and formatting data before it have run nowhere (the virtual phone has no USB device side and no PIN entry). |
| F62 | `lumen-install install`, `restore` (D102 steps 3 and 4, D104) | The installer could look and try, not install. | `install`: signature first; only a model marked proven, an unlocked bootloader, not the recovery's fastboot; writes `init_boot` where listed, else `boot`, fitted to the size the bootloader states; dm-verity values from `--vbmeta` files; the phone's own image kept on the PC and read back first; then the word `erase` (or `--erase-my-data`); then `--programs` is sent. `restore` writes the kept image (or `--image`) back. Reference phone: refusals wrote nothing; install, start and `restore --image` of an earlier Lumen image worked. Open: `restore` with the maker's own image was not run; `init_boot` and two-slot phones only in unit tests; no other model is marked proven; no release key built in. |
| F63 | `init` `setup` (`Shown`, `Painter::draw_setup`), `lumd` `setup::receive` (reports), `lumproto::setup_said`, `lumen-install` `verdict` (D105 (1), D102 (2), task I9) | (1) During set-up the phone showed only the start-up light. (2) The installer said whether it would write only by refusing. | (1) A screen with four steps, percent, what to do, and any error in plain words. The receiver's one-byte reports are shown, never acted on: "Lumen starts" comes only from init's own verified mount. (2) `check` ends and `install` begins with a plain yes or no and the reason. Reference phone: gone through with a wrong and the right image. Open: receiving, checking and starting pass in about a second and were looked at as PC renders only; Lumen cannot draw while the phone is in its bootloader; no set-up screen while the charging screen is up. |
| F64 | `lumen-install` `try --write`, `install --untested-model`, `restore` (slot), `fastboot::set_active`; `init` try mode (`storage::memory_node`, capability, `bsg`), `lumd` `fingerprint` (D108) | Where the bootloader starts nothing from memory, the first start of Lumen was the install: nobody could try it without giving up system and data. | A try written to the start-up partition only; programs into memory through dm-verity; all storage read-only, no CAP_SYS_RAWIO, no `bsg` nodes. Reference phone: of 37 partitions 35 identical during the try; `boot` was written on purpose, `expdb` is written by the maker's bootloader in fastboot mode. `restore` and `install` worked after. Not proven: two-slot phones, `init_boot`, an untested model. |
| F65 | `init` `main` (`/dev/urandom` first, `asks_try`) | A dev change (never in a commit) built a `HashMap` while `/dev` was empty; before kernel 5.6 the standard library may take its seed from `/dev/urandom`, so PID 1 panicked 3 ms after start, in a loop. | The node is made before any other code; the early try question uses no map; a failing dev image ends in a kernel panic so the crash record keeps the reason. Reference phone: runs. Open: the virtual phone has no old-kernel run (U15). |
| F66 | `init` `propsvc::Pending`, main loop (FL10) | A property request was read inline with a 250 ms wait: a silent vendor process could hold up reaping, supervision and power-off in PID 1. | No read waits. Unfinished requests wait on the loop, at most 32; when full, the longest-waiting one gets a last read, an answer and is closed. Test: 37 silent clients, all handled in under 200 ms. Reference phone: vendor sets answered as before. |
| F67 | `appd` `store::Entry.version`, `goes_back`, `mount_file` (S30) | The downgrade check read the mounted app's version: an app that failed to mount or was removed could be replaced by an older signed version. | The app list keeps the highest version ever installed; installs and mounts are checked against it. Old lists read as version 0 and take the mounted version at the next start. Reference phone: v3 over v4 refused in every way tried. |
| F68 | `xtask` `build_as` (path remap), `repro`, `rust-toolchain.toml`, CI job `repro` (S18) | Shipped programs held the builder's own paths and the compiler was whatever `stable` meant that day: nobody could rebuild a signed program to the same bytes. | Compiler pinned to 1.100.1; source and cargo folders replaced by fixed names; `cargo xtask repro` builds the 7 release programs from another path: all the same bytes, no path of the machine. Open: a second machine (the CI job is the first try), the ramdisk and image as a whole. |

## Open findings: reach (every phone, every maker)
- **U1 → D91 · the proof gap.** One test phone cannot prove a whole-project rule. Build a **vendor corpus**: public
  firmware of about ten phones (Pixel/Tensor, Qualcomm, Exynos, Unisoc, MediaTek; Android 8 to 16; one and two slots;
  HIDL, AIDL, APEX), never in the repo. Host tests run every vendor-edge reader over it (`lp`, `avb`, fstab, rc scripts,
  ueventd rules, VINTF, sepolicy, APEX, linker config) and print what each phone would get. Second: boot the image in an
  arm64 virtual phone (Cuttlefish or QEMU `virt`) in `check`, which proves the GKI + KMS path with no hardware. A step
  is "done for all phones" only when the corpus passes. Built so far: F36, F40, U12.
- **U2 · Phones without `super`**: done in init (F43), virtual phone only. Open: the fstab in the device tree is not
  read (partitions are found by Treble's names); no real phone of that layout has run.
- **U3 · GKI phones (Android 12+)**: images, module loading and the storage wait are done (F41, F42), virtual phone
  only. Open: a real GKI phone; `exec … modprobe` and Pixel's `insmod.sh` lists in vendor scripts (Lumen loads the
  `*_dlkm` load lists instead; per-model lists are not read; later work: V5); parallel loading. Phones whose bootloader
  names no `boot_devices` still link any disk's partitions (F47): read the controller from the fstab in the device tree
  there.
- **U4 · Screen on modern kernels**: init's screens are done (F49), virtual phone only. Open: a real phone's panel (one
  that connects only after its driver's deferred probe needs the hotplug uevent, not just the card's node); panel power
  and backlight through KMS properties; touch in init's PIN screen there (not run); most splash frames were late in
  emulation (not measured on hardware); the shell's GPU path on KMS (GBM/EGL through the vendor's driver, or the
  composer HAL where shipped); `composer` and `kms` behind the one `Display` trait in `screen`.
- **U5 · Hardware key holders.** Backends: MediaTek's HACC, and (2026-12-27, S2) KeyMint/Keymaster in a secure world and
  Weaver, which counts the guesses; these two seen working on the virtual phone only. Open: Gatekeeper (D51 (3), D57).
  See S12 for what happens without one.
- **U6 · Docs said more than the code.** Done 2026-12-19: DESIGN.md §2 says which blocks are traits (display, input, key
  guard) and that no mainline backend exists; ROADMAP.md says what is.
- **U7 · Not checked here, worth a look with the corpus:** vendors with 32-bit HALs on a 64-bit kernel, 16 KiB page
  kernels (Android 15+), erofs/f2fs vendor partitions with compression the kernel lacks.
- **U8 · Names a phone compiles into its system**: done (F44, D100).
- **U9 · `skip_initramfs` phones with a gzip-packed kernel** (most Qualcomm phones with two slots from 2017-18): the
  skip word can only be renamed in raw and LZ4-packed kernels (F45). Needs our own inflate reader in `bootimg/gzip.rs`,
  total on broken input; until then such a phone gets an error at image build, never a wrong start. GitHub issue 3.
- **U10 · The ramdisk holds all of Lumen** (7.4 MiB; Galaxy A21s has 1.6 MiB to spare, Pixel 9's `init_boot` 3.6). D103:
  a read-only image on the system area, opened through dm-verity with the root from the signed ramdisk. Built: F56, F57,
  F58, F60, and the whole install (F62). Phones without `super` keep it at the end of the data partition (D107, F61:
  virtual phone only).
- **U11 · `lum` killed in the middle of a request left the bridge deaf**: fixed (F54). Open: the same test on a second
  USB controller (only MediaTek's so far); `lum logs` still never ends by itself; a greeting after a killed `lum` can
  cost 1.5 s (a link reset that the phone's controller survives would make it free).
- **U12 · The virtual phone in `check`**: `cargo xtask check` runs all its cases on a PC that has its parts
  (`tools/corpus/virt-fetch.sh`), and says so when it does not. Open: CI has no parts and no QEMU, so GitHub skips it.
- **U13 · `try` from memory on a real phone** (F53): needs a phone whose bootloader does it (Pixels do). Also open:
  phones with `init_boot`, where the image sent is `boot` with Lumen's ramdisk and the bootloader decides which ramdisk
  it uses; a notice on screen in try mode (task I8); a maker's program with raw storage access in try mode (not starting
  the key and secure-storage helpers there would close most of it).
- **U14 · One ramdisk for every phone** (D102: the release file is the same for all): the ramdisk carries the reference
  phone's verity values (`lumen/verity`), its restart-flag partition (`bcb=`) and Lumen's kernel modules built for its
  kernel. D104: the installer adds plain values only, never code. Step 1 built (F55: dm-verity values). Open: the
  restart-flag partition, modules, the installer's `install`.
- **U15 · No old-kernel run of the virtual phone** (F65): its kernel is 6.6; a fault that only kernels before 5.6 show
  (the reference phone runs 4.19) passes there. Until one exists, a start-up change runs from the reference phone's
  `recovery` before it goes to `boot`.
- **S12 CRITICAL → F25 (step 1 built; step 2 = TEE guards, U5) · The disk key was stored in the clear on every phone
  without HACC**, so encryption protected nothing on Qualcomm, Exynos, Tensor or Unisoc. Step 1 (D56): a PIN guard with
  an Argon2id stretch, the floor on every phone. Step 2: the TEE guards (U5).
- **S13 → F31 · The PIN wrap was a construction of our own** (`pinkey`), which D16/D19 mean to avoid: bare SHA-256
  labels, an XOR pad, no authentication of the wrapped key. Now standard libcrux parts. The Argon2id pass count with a
  chip key is still open (F31).
- **S14 → D93 · Nothing checks what boots.** On an unlocked bootloader anyone with the phone for a minute can write a
  `boot` that records the PIN (D48). The generic answer: phones that accept a user key (`avb_custom_key`: Pixels,
  Fairphone, others) can be relocked on Lumen's own key, and KeyMint keys can be bound to the verified-boot state so a
  changed boot cannot open the disk. Build AVB signing in xtask and that binding; say plainly on the dashboard which
  phones can never have it (seccfg stays never-write).
- **S15 → D92 (way (a)) · Vendor code runs unconfined.** Without SELinux a vendor HAL (old, closed, the first thing an
  AI-driven attacker will fuzz) is held only by its uid and capabilities, on a vendor kernel that gets no patches.
  Chosen: (a) load the vendor's own SELinux policy into the kernel (a kernel feature, not an Android program; already
  parsed for D82) with Lumen's domains added, which confines every HAL as its maker tested it. Rejected: (b) our own
  namespaces and seccomp per HAL from measured profiles, which breaks on phones nobody measured.
- **S16 → F27 · Kernel hardening switches were never set.** Set now where the kernel has them. Open:
  `modules_disabled=1` once boot settled.
- **S17 → F28 for (1) and (3) · App sandbox gaps.** (1) `clone` with any flags: done. (2) Open: `chroot`, not
  `pivot_root` + unmounting the old root. (3) Limits: done for threads, descriptors and `oom_score_adj`; memory budgets
  and a pressure watcher open (D96). (4) Open: argument checks (mmap/mprotect W^X where an app needs no JIT) need a
  small BPF assembler in `lsys`.
- **S18 · D19 is half built.** Done (F68): pinned toolchain, `cargo xtask repro`, CI. Open: no advisory check in `xtask
  check` (D19 (3)), no constant-time check (D19 (4)), no key list with rotation and revocation (D19 (5)); `repro`
  compares two paths on one machine, not two machines or the whole image. Anyone should be able to rebuild a signed
  image bit for bit: that is what makes an open OS checkable.
- **S19 → D94 (before M5) · Updates come last (M7).** When machines find bugs in hours, the defence is the time to a fix
  on every phone. A signed, rollback-safe system update (the image is one ramdisk: small and atomic) should move ahead
  of M5, and the dashboard should show the vendor patch level Lumen cannot fix.
- **S20 · Build-time defences not used:** pointer authentication and BTI (no-ops on older CPUs, so still one image),
  stack protector or shadow call stack for the `unsafe`-heavy crates. Each needs a measurement against the 60 fps floor
  first. Seen 2026-12-27: the pinned stable compiler (D19) has no switch for pointer authentication or BTI. **Memory
  tagging (MTE): built 2026-12-27** (`vendorrc::tagging`) for the maker's programs, where the kernel reports it: their
  own C library (Android 12 and newer) is told to tag its heap. One that ends five times in a minute on a bad access
  runs without it until the next start, so an attacker who can end a program that often gets an untagged one (the log
  says so). Proven on the virtual phone. Not run on a phone that tags memory; its cost there is not measured. Many
  bootloaders keep it off: nothing changes there. Open: the shell and `sensors`, which load the maker's libraries into
  Lumen's own process.
- **S21 · Testing against a machine attacker.** Add coverage-guided fuzzers for every foreign reader and Miri over
  `lsys`/`binder`/`appproto` (351 `unsafe` sites, 109 in `lsys`) as dev-only tools, run continuously, not only in
  `check`.
- **S22 → F33 · Make "total on input" mechanical**: done, the compiler holds the rule in the 16 parser crates.
- **S23 · The shell is a large trusted process:** it hosts the vendor GPU library, reads every app's tree and pixels,
  and since D87 sees the PIN as it is typed. Later: PIN entry in a small process of its own; the compositor apart from
  system UI.
- **S24 · Network.** (TLS 1.3 with the hybrid exchange: built 2027-01-01, `crates/base/tls`, D157, and
  used by `webd`, the one way out for apps, with a rule a handle; names in the open and the MAC address stay.)
  DNS is plain; no TLS exists; the D16 key exchange (X25519 + ML-KEM-768) is used nowhere yet. Before
  any app gets a network handle: TLS 1.3 with the hybrid group from verified code, encrypted DNS, per-app allow lists
  (D23), MAC randomisation.
- **S25 · Write the threat model** (SECURITY.md, one page): the attackers (network, a hostile app, USB, a thief, a
  minute alone with the phone, the supply chain, a machine that finds bugs at scale) and what holds against each on each
  class of phone. Every security step then names the row it closes.
- **S26 · Rule and code disagreed** (init clears the boot command in `misc`/`para`): done, the rule names it (D109).
- **S27 HIGH → D95 (way (a)) → F29 · Installing an app handed the kernel a filesystem made by a stranger.** The
  signature only proves which developer made it, and anyone may be one (D54); dm-verity only proves the bytes are the
  signed ones. A broken ext4 image would reach the kernel's ext4 code outside every sandbox. Built: (a) appd accepts
  only the exact shape `ext4fmt` writes. Not chosen: (b) our own flat format served by appd as file descriptors; (a)
  keeps D54 and zero-copy mapping.
- **S28 · The bridge is authenticated, not protected.** After the signed challenge nothing binds or encrypts the session
  (D62 says later): something between the computer and the phone (a hub, a charger) can take over an approved session.
  Build the X25519 + ML-KEM-768 session D62 names before the bridge leaves USB.
- **S29 → F32 · Test paths shipped in the trusted shell** (`--script`, `--app`, `--demo`, `--play` and their scripted
  input): now refused without the `dev` feature.
- **S30 · Small:** appd's downgrade check: done (F67). Open: `lumen_hacc` has one kernel's struct layouts in code (right
  for a per-kernel module, and never loaded with force); it needs a build per kernel line, or it stays this phone's
  only.
- **S31 · Small, from the last reads.** The fscrypt layer (D52's second choice) uses version 1 policies (key by
  descriptor in a session keyring); kernels from 5.4 have version 2 (HKDF, keys checked and removable by the kernel):
  use it where the kernel has it. `lumicon` and `diskcrypt` were read line by line: nothing found. The rasterizer under
  the icons clamps and has a test for it, but indexes its buffer directly: S22's lints are for such code, since a panic
  there ends the shell (FL1).

## Open findings: how the OS flows (third pass, 2026-12-19)
How work moves through the system: boot, a frame, a touch, an app's life, a failure, a build. Good: boot is one
readable, timed sequence; services are supervised from one table; the app protocol is generated from one schema with
versioned fields; every on-disk format carries a version; app images are checked page by page. Missing or fragile:

- **FL1 HIGH → F26 · The lock lived only in the shell's memory**, so anything that ended the shell opened the phone.
  Fixed: init holds it.
- **FL2 HIGH → F30 (a), F34 (b)(c) · One app could freeze the whole screen**: (a) a blocking send to an app that stopped
  reading, (b) an unbounded queue drained before each frame, (c) waiting for appd inside the frame loop. Fixed.
- **FL3 → F35 · Two ways of waiting for things**: init had one event loop (D39), the shell a thread per source. Fixed:
  the shell waits in one place too.
- **FL4 · A frame has no clock.** The loop draws when something changed and is paced only by `present` blocking;
  animation time is "when the loop started", not when the frame will be on the glass; the touch resampler (D27 (1)) is
  written and tested but used nowhere; refresh rates other than the panel's default are not read or chosen. Build the
  pipeline once: vsync from the display (composer callback, KMS event) → predicted show time → touches resampled to it →
  toolkit → render → present, with every frame's times kept (today a slow frame is a printed line). 90/120 Hz phones and
  "a dropped frame is a bug" need this.
- **FL5 → D96, D139 · Apps have no life cycle.** States and switcher built 2026-12-27 (tasks/V1.md). Open: jobs and
  notices. The states (shown, hidden, frozen, ended), what an app is told and when, and the memory order should be
  designed before more SDK is built on the old shape (one app at a time, killed when its window closes).
- **FL6 → D97 · The shell is five programs in one.** Compositor, home, lock, Settings, Wi-Fi screens, keyboard, file
  picker and the dev/test harness (about 40% of `main.rs`) share a process and a 1 650-line file. Split into a
  `compositor` library (scene, frame loop, app windows and surfaces), system screens as modules on it, and the dev
  harness as a dev-only program (S29). S23's separate PIN entry becomes possible after that.
- **FL7 · No way out of a failure.** A shell that ends 5 times in a minute is "STOPPED … not started again this boot": a
  dark phone. An init panic restarts, forever if it repeats. Nothing survives a restart to say why (pstore is only in
  `probe`). Needed: init's own fallback screen (restart, safe start without apps, erase), a count of failed boots, and
  the last boot's kernel log read from pstore into a file at boot.
- **FL8 · No log pipeline.** Everything goes to the kernel's ring buffer: no levels, no per-service file, lost at
  restart, shared with the kernel's own lines. D23's dashboard needs an event log anyway. One pipeline: services write
  lines to init's sink (exists for vendor code), init keeps a bounded ring on /data, `lum logs` and the dashboard read
  it.
- **FL9 · Time.** UTC only; no time zone, no setting the clock from the network, nothing keeps the RTC right. Signature
  dates, TLS later and alarms all need it.
- **FL10 · PID 1 could be made to wait**: done (F66).
- **FL11 · The build pipeline stops at the PC.** `check` builds and tests for the host only. In no gate: building what
  ships for the phone's two targets, building a release image, comparing screenshots (62 are looked at by hand;
  ROADMAP's "host screenshot tests" compare nothing), a boot-and-run test on the phone, a benchmark that fails on a
  regression. Proposed: `check` (host) → `check --device` (cross-build every shipped crate in both shapes, release image
  dry build) → `smoke` (test slot: boot, `lum info`, scripted shell run, 0 late frames, shot compared) → release
  (reproducible build, sign). Also: xtask `run`/`shell` and `device.toml` still carry adb and Pulsar-takeover paths
  (dead; against D22 and D63).
- **FL12 · Memory is nobody's.** The shell allocates an app's surfaces (up to 4 × 2 × 32 MiB) on the app's word; nothing
  is counted against the app (S17 (3)). Bound surfaces by the screen and charge them to the app.
- **FL13 · The kernel boundary is written many times.** `lsys` is meant to be it, but `appd::launch`, `appproto::conn`,
  `shell`, `init` each declare their own libc functions and constants (`MS_RDONLY` in five places): 351 `unsafe` sites
  where one audited layer would do. Move them into `lsys`; other crates then need `#![forbid(unsafe_code)]`.
- **FL14 · Small stores are each their own.** The app list, saved networks and approved computers each write "temp file,
  sync, rename, sync the folder" by hand. One `lsys` helper.

## What this audit did not read (say so, do not assume)
- **Read line by line** over the three passes: init `main`, `storage`, `keyguard`, `devmode`, `services`, `propsvc`,
  `vendorboot` (first half), the header and PIN parts of `userdata`; `lsys` `sandbox`, `event`, `become_user`; `appd`
  `launch`, `main` (install), `image`; `appproto` `conn`, `wire`; `shell` `main`, `surface`, `remote` (head); `crypto`,
  `pinkey`, `imgsig`, `lumfile::read`; `lumproto::auth`, `lumd::gate`; `kmod/hacc`; `display`, `screen` (present),
  `ui::frame`; `lumicon`, `diskcrypt`, `text::raster::line`; xtask `check`/`run`.
- **Searched, not read:** `wifid`, `home`, `system`, `vendorrc`.
- **Not opened:** `binder`, `composer`, `sm`, `hwsm`, `lumd::session` (these five were read line by line on 12-13),
  `gles`, `render::gl`, the rest of `ui`, `text`, `ext4fmt`, `input`, `power`, `pinscreen`, `charger`, `splash`, `lum`,
  `sim`, the apps. The drawing code (`render::gl`, `ui`, `text`) holds only our own data; `ext4fmt` gets its read when
  D95's strict reader is written against it.

## Order proposed
S12 step 1 → FL1 → FL2 (with FL3) → S27 (D95) → S16, S17 (1)(3), S22, S29 → U1 corpus → U3 + U4 (GKI: modules, v4
images, KMS in init) → U2 → S13 → S15, S14 (after the decisions) → S19 updater → U5 TEE guards when a phone is here.
FL4, FL7, FL8, FL11 fit between; FL5 and FL6 after the decisions. Apps (D89) continue beside it, but no new phone basic
counts as done before the corpus exists.

# Audit 2026-12-13 (whole system: safer, faster, better)

Read line by line: `lumd`, `lumproto`, `binder` (parcel, driver, fmq, handle/AIDL readers), `sm`, `hwsm`, `lsys`,
`props`, `init`, `lp`, `dm`, `render` core. Second pass, only the parts that read bytes (every index, length and
allocation): `vendorrc::elf`, `apex` zip reader, `vintf::xml`, `bootimg`, `text::font` outlines: no reachable panic or
out-of-bounds in release builds. Not read line by line: `composer` (gralloc, aimapper, composer3), `binder::inproc`,
`gles`, `render::gl`, `ui`, `input`, `vendorrc::script`/`ueventd`, `shell`, `sim`, `lum`, `xtask` (see N1).

Release builds use `panic = "abort"`: a panic reachable from another process's bytes ends the whole daemon, and in
`lumen-init` it is a kernel panic. "Cannot panic on input" is therefore a safety property, not style.

## Fixed in this audit (`cargo xtask check` ok; all proven on the phone 2026-12-13, see below)
| # | Where | What was wrong | Fix |
|---|-------|----------------|-----|
| F1 | `binder/fmq.rs` | Ring counters shared with the other process could make `read`/`write` copy outside the mapping, driven by a HAL. | Counters checked (`used`); grantor offset 8-aligned, extent bounded. Tests. |
| F2 | `binder/hidl.rs` `Handle::parse` | Sender's counts sized an allocation (negative: abort); fd numbers were duplicated unchecked, so a handle could name *our own* fds. | Counts checked against the buffer; fds duplicated only when the parcel carries this buffer's fd array for exactly those fds. |
| F3 | `binder/parcel.rs` `Reader::take` | `pos + n` could wrap: panic, abort. | `checked_add`; header read through `get`. |
| F4 | `binder/driver.rs` `serve_one` | Single `fd` objects a handler did not read stayed open: any caller could fill a service manager's fd table. | `Reader::close_unread_fds` after every served call, as libbinder does. Unchecked index and subtraction made total. |
| F5 | `init/main.rs` reaper | With no child at that moment PID 1 parked for ever: later children were never reaped, an ended vendor service never restarted. | Spawners wake the reaper (`child_started`). |
| F6 | `init/main.rs` | An empty `bridge=` indexed `argv[0]`: kernel panic. | Empty value = no bridge. |
| F7 | `init/main.rs` (was S4) | A panic on any init thread was a kernel panic with no line saying why. | Panic hook: logs it, then restarts the phone. |
| F8 | `init/storage.rs` (was S6) | `super` is unverified, so a logical partition named `dev`, `proc` or `lumen` was mounted over ours. | A mount point must be an empty directory (changed by V3). dm-verity with pinned values: I6 (D41, D47) ✅. |
| F9 | workspace (was S9) | 7 `unsafe` blocks had no reason written down. | Written; `clippy::undocumented_unsafe_blocks = "deny"`. |
| F10 | `vendorrc/elf.rs`, `bootimg` (was N3) | File-chosen numbers added unchecked. | `checked_add`. |
| F11 | `binder/src/broken.rs` (part of N2) | No reader was tested with broken bytes. | Seeded mutation tests: 130 000 inputs per run of `check`. |
| F12 | `lsys::become_user` (was S5) | A service with a `capabilities` line kept the full bounding set, so exec could give back more than the line allows. | As AOSP: the bounding set is cut to the line, for root services too; non-root without a line also loses inheritable ones. `PR_SET_NO_NEW_PRIVS` deliberately not set for vendor services (AOSP doesn't; vendor fs_config may grant file capabilities). |
| F13 | `init/storage.rs` (was S10) | Logical partitions were mounted without `MS_NOSUID`. | `nosuid` on every partition except the vendor side (`vendor*`, `odm*`): it also turns file capabilities off, which AOSP lets a vendor give its binaries. Stock images hold no setuid/setgid file. |
| F14 | `lumd/session.rs` (was S8) | A fast host `push` to a slow disk grew memory without limit; streams were not capped. | Queue of 64 frames (1 MiB) per stream, then the host waits; at most 32 streams. Left as it is: the connection is one ordered pipe, so a full stream holds the others, and a child that never reads its stdin can hold the bridge until it ends. Per-stream credits would fix that; not worth it for a dev-only bridge (D42). |
| F15 | `shell/main.rs` (was P2) | The script slept 400 ms for the new input device (D18). | It waits for the input stack's `Added` event. The other sleeps are script pacing: fine. |
| F16 | `init/devnodes.rs` hotplug (N1) | Any process with CAP_NET_ADMIN (vendor HALs can have it) could send uevents that PID 1 obeyed: make any node, delete any file, write firmware outside /sys. | `lsys::uevent_recv`: only netlink port 0 (the kernel), as AOSP's ueventd; names checked even then; forged ones logged without a flood. |
| F17 | `vendorrc::ueventd::apply`, `apply_ownership` (N1) | chown/chmod by path followed a swapped-in symlink. | `lsys::set_owner_mode`: open with `O_PATH` and `O_NOFOLLOW`, type checked, changed through `/proc/self/fd/N`. Trap: std's `OpenOptions::custom_flags` drops O_PATH on musl, really opens the device, and one driver blocked boot for 2 minutes; `open(2)` is called directly, a FIFO test holds it. |
| F18 | `vendorrc::script` (N1) | `ownership`, `apply_ownership`, `Service::command` indexed vendor lines unchecked. | Slice patterns; any other shape is an error line. |
| F19 | `input` decode/evdev (N1) | A uinput device's creator picks its ranges: `ABS_MT_SLOT.max + 1` sized an allocation, axis maths overflowed. | Slots bounded (64); axis maths in i64. |
| F20 | `binder::inproc` `HandleRef::parts` (N1) | A negative native handle count became a read over all memory. | Counts outside libcutils' 0..=1024 give an empty handle. |
| F21 | `init/logsink.rs`, `composer::commands::replies` (N1) | Peer bytes read with guarded `[i]` (safe, but against the rule). | Slice patterns. |
| F22 | `lp` + `init/storage.rs` (N2) | `super`'s geometry sizes were multiplied unchecked and sized PID 1's read buffer: a wrong `super` was a kernel panic. | Checked slot offsets; a size larger than the block device is refused before allocating. Tests with correct checksums. |
| F23 | N2 | Readers of foreign bytes without broken-input tests. | Dev-only crate `broken` (seeded mutator, never shipped), used by every reader: 20 000 inputs per reader per `check`. |
| F69 | `render/gl.rs`, found 2026-12-27 by a long page in Reader | Any sandboxed app could end the shell: a card or text taller than the GPU's largest texture (639x9064 on the GE8320), or letters too big together for the glyph atlas, ended the frame loop. | A layer over 4096 texels keeps a full-sharpness window around the part on screen; text over the atlas is painted in rounds. The page that ended the shell opens on the phone. Not shown: a single letter bigger than the atlas (1024). |
| F70 | `ui` `Gesture::Drag`, `shell/remote.rs` (V1 step 5 part 5, D141) | A dragged app sheet would have covered the status bar and home bar. Found before it shipped. | A solid view stays in its own place in the order; every sheet of an app is one (test). |
| F71 | `ui/scroll.rs`, found 2026-12-27 on the phone | A list thrown past its end counts as moving for 1.06 s but looks still after 0.45 s: every tap in between was lost. | A touch only stops a list whose content passes a pixel a frame or more (`Scroller::passes`, test). |

**On the phone (2026-12-13, test images in `recovery`):**
- F1–F15: init up in 35 ms, drivers as before; `shell --script` twice with 0 frames over 20 ms. system, product and
  APEXes are `nosuid`, vendor is not. Allocator and composer hold only `0x800000` in every capability set, bounding set
  included.
- F16–F21: permissions as before (82 nodes, 273 of 905 vendor lines, 57 ms), hotplug through the kernel-only path, HALs
  up.
- F22–F23: storage maps product, system and vendor through the bounded read (31.5 ms); the bridge works over USB.

## Open findings (ordered by value; each is a small step unless marked DECISION)
Numbers keep their first names; S4, S6, S9, N3, S5, S10, S8 and P2 were fixed (F7–F10, F12–F15); N1 gave F16–F21, N2
F22–F23.

**Safety**
- S1 ✅ **D37 + D46, task I4 (proven on the phone)** Service managers (`sm`, `hwsm`) had no access control: any process
  could register or replace any name. Now init answers who owns a name, from what the vendor's scripts declare.
- S2 ✅ **D38/D45, done 2026-12-13 (tasks/I3.md)** Every Lumen daemon ran as root with all capabilities. Now each has its
  own uid, the few capabilities it needs and a seccomp filter.
- S3 ✅ **D39, done 2026-12-13 (tasks/I2.md)** Nobody restarted a daemon that ended. Now init's service table does, with
  the reason logged; a crash loop stops and is reported (D18).
- S7 ✅ **D42, task I5** `lumd` (dev bridge) and `/tmp/lumen/` in `vendor::PROGRAM_DIRS` could ship by accident. Now
  behind the `dev` feature; `xtask image --release` refuses dev parts.
- S11 ✅ **D82, done 2026-12-18 (`vendorrc::sepolicy`, `vendorrc::pathre`, `init/src/propsvc.rs`)** Init checked property
  setters by uid only. Now a vendor process is answered as Android's SELinux would, from the policy the partitions ship,
  without running SELinux: domain recorded at start, forked processes followed through `/proc`, `property_service set`
  rules and value kinds checked; enforced, refusals logged. Phone: 881 set rules, 1436 file labels, 1496 contexts read
  in 147 ms on a thread of its own during the PIN wait; all 8 vendor sets of a boot allowed with their domains.

**Speed**
- P1 ✅ **D43, done 2026-12-16 (BENCH.md "D43 / audit P1")** `render::Scene` looked layers up by scanning, O(n²) a frame.
  Linear now: 1000 layers 8.2 -> 0.35 ms a frame on the phone, 5000 233 -> 4.3 ms.
- P3 `lumd` shot: `downscale` and PNG encode run on the full frame in one thread; only matters for agents.

**Not audited yet**
- N1 Read 2026-12-13: `vendorrc::script`/`ueventd`, `init` devnodes/logsink/firmware, `input`, `binder::inproc`,
  `composer` (fence and handle fds: every one owned once, closed on every path; nothing found) → F16–F21. Left: `gles`,
  `render::gl`, `ui`: our own data only, so a question of speed, which D43's benchmark answers.
- An app's own page title ✅ D142: the switcher says which app each card is. Left: on the page itself nothing does.
- Opening the switcher dropped one frame now and then ✅ B58.

## Better ways to build the core
Answers (2026-12-13): 1+2 → D39, 3+4 → D40 (built at M3), 5 → D41 (before M3), 6 → the rule in CLAUDE.md, 7 → D43. Order
of work: D39 (init) → D38 (daemon users; needs D39's table) → D37 (name owners; needs D38's uids) → D42 → D41; D43's
benchmark any time.
1. **One event loop instead of a thread per thing.** `lsys` gets an epoll reactor (fds, timers, pidfd/signalfd for
   children); init, `lumd` and the service managers become single-threaded state machines: less memory, no lock order to
   get wrong, deterministic tests, and no F5-type bugs.
2. **Supervision as a first-class part of init** (S3 + S2 together): a declared table of services (binary, uid,
   capabilities, seccomp profile, restart rule, what it must be ready before), as vendor HALs have in their scripts.
3. **Lumen's own IPC for apps (M3) should not be binder**, which stays the language for vendor code. Unix sockets with
   fd passing + sealed memfd rings (`F_SEAL_SHRINK|GROW` makes the F1 class of bug impossible), one schema that
   generates both sides, every message length-checked. Peer identity from `SO_PEERCRED`.
4. **Capabilities as file descriptors.** An app gets nothing by name; what it may use arrives as an fd from the system.
   D23's "Ultra secure" mode becomes a property of the design and the security dashboard exact: every grant is one fd,
   logged in one place.
5. **Verified boot first, then everything trusts the layer below** (D19): vbmeta → dm-verity tables for the logical
   partitions → signed Lumen ramdisk. At the time nothing between the bootloader and our code was checked.
6. **"Total on input" as a rule in CLAUDE.md**, enforced by N2's fuzz tests.
7. **Frame pipeline scaling** (P1) and, when measured, moving layer painting off the compose thread (paint ahead, D36,
   already has the shape: a worker paints, the compose thread only composites).

## Audit of the driver system, 2026-12-27 (V)

Is the bring-up of makers' drivers right for all phones, held against published source? Five readers, one part each,
against AOSP at several releases, makers' kernels and LineageOS trees; counted over the corpus (393 folders: 15 stock
phones, 378 LineageOS trees, so a count says "the phone's files ask for it", not "seen failing"). Nothing below ran on a
second phone. "Fixed" means built, tested on files, and the reference phone starts as before.

AOSP = android.googlesource.com/platform, LOS = github.com/LineageOS.

| # | Where | What fails | Phones | State, source |
|---|---|---|---|---|
| V1 | `gles` `find_driver` | A GPU driver in one file (`libGLES_mali.so`) is never found: no screen. | 62 | Fixed: one file before the pair, for each name the phone gives, then whichever is there. All 5 driver folders in the corpus give a driver. AOSP `frameworks/native` `opengl/libs/EGL/Loader.cpp` (8.0 to main) |
| V2 | `props` `boot.rs` | A bootconfig list (`"a", "b"`) keeps its quotes: the disk is not recognised, the phone does not start. | newer MediaTek | Fixed: lists joined with commas as Android's init does. Seen on the virtual phone. AOSP `system/core` `fs_mgr/fs_mgr_fstab.cpp` (12, 14) |
| V3 | `init` `storage.rs` | `/vendor_dlkm`, `/odm_dlkm`, `/odm` are refused where `vendor_boot`'s ramdisk already has files there: their modules never load. | 3 of 5 images; up to 84 | Fixed: the partitions Android itself has are mounted over what the ramdisk has there; any other name still needs an empty place. `/vendor` seen on the virtual phone. LOS `android_device_google_zuma` `BoardConfig-common.mk` |
| V4 | `init` `kmods.rs` | `system_dlkm` is never loaded; Wi-Fi modules need `rfkill` from it (Pixel 9). | 94 name it | Fixed: loaded first (no phone with one has run it) |
| V5 | `init` modules | Modules named only by scripts or `init.insmod.*.cfg` are not loaded (touch, sound, Wi-Fi). | 210 | Fixed: `vendorrc::modules` reads the makers' `modprobe` lines and loader scripts, `init` does them itself; `system_dlkm` lists found in the kernel-named folder (V4). Corpus: 4,758 such lines on 311 phones done, no script it holds left unread. No phone that needs this has run it. Open, LOW: 16k-page folder, `modules.audio.*.blocklist`, `wait`, Samsung's `wifi` argument, `modprobe -r` |
| V6 | `wifid` | The first wireless interface by name was taken: `p2p0` before `wlan0`. | 276 name `p2p0` | Fixed: the maker's `wifi.interface`, else `wlan0`. AOSP `hardware/interfaces` `wifi_chip.cpp` (10, main) |
| V7 | `wifihal`, `vendorrc::wifi` | Wi-Fi drivers and supplicants with AIDL only are not spoken to. | 5 of 15 | Fixed: the chip and the supplicant are each asked by the interface the phone declares, AIDL first. AOSP `wifi/aidl` `IWifi.aidl` (14 and main, the same methods), `default/wifi.cpp`. Corpus: supplicant and control socket found on all 15 phones whose scripts have one (6 AIDL, 9 HIDL). The reference phone (HIDL) joins as before; no AIDL phone has run it. Pixels keep the chip's driver in an APEX: V15 |
| V8 | `vendorrc::fstab` | The chips' firmware partitions (`/vendor/firmware_mnt`, `/vendor/dsp`, `/efs`, `/persist`) were not mounted; `noload` was given to every filesystem; `slotselect` was ignored. | 286; 108; 29 | Fixed: all places of the maker's own, read-only, each filesystem's own options, the slot's partition. LOS `fstab.qcom` of OnePlus, Xiaomi, Motorola; Google crosshatch |
| V9 | `init` | Qualcomm's helpers (`rmt_storage`, `tftp_server`, `pd-mapper`) never start: Wi-Fi of chips whose radio runs on the modem. | 258 to 282 ship them | DECISION: it means running the modem (DRIVERS §8) |
| V10 | `init` | The secure world's daemon (`qseecomd`, `tzdaemon`) is not started for the key store. | up to 351 | Built 2026-12-27 (D149, tasks/S2.md): found by the policy or by who waits for it, runs before /data opens where a PIN keeps the data; proven on the virtual phone, no phone with a real secure world has run it. Open: Lumen's own stand-ins for Trusty's and OP-TEE's (S2 step 4). Google crosshatch `init.hardware.rc` line 77 |
| V11 | `init` heat | (a) thermal daemons written as `/system/vendor/bin/…` were skipped; (b) Unisoc's by its labels; (c) limits inside the thermal HAL (Pixel); (d) no floor of Lumen's own. | 67; 2; 25; all | (a), (d) fixed: that path is `/vendor`; over 68 °C at the battery the phone turns off (AOSP `BatteryService`). (b), (c) open, HIGH |
| V12 | `init` `devnodes.rs` | Block devices lie in `/dev` and not `/dev/block`; no `/dev/block/platform/…/by-name`; UFS RPMB has another name. | 320; 188 | Open, HIGH. AOSP `init/devices.cpp` (8.1 to main) |
| V13 | `vendorrc` scripts | `override`, `setenv` and the event `zygote-start` were ignored; the hardware's own script was read last. | 77; 69; 51 | Fixed as AOSP `init` has it |
| V14 | `init` | A shell on the maker's own partition could be started by a maker's block (D63). | 24 | Fixed: refused by its label |
| V15 | `init` | `init.svc.<name>` is never set; `ro.product.*` not derived; `odm`'s properties lose from `vendor`'s; `import` in property files skipped; `task_profiles` ignored; drivers in APEXes refused. | 389; 15 of 15; 6; 3; 324; 26 | Open, MEDIUM. AOSP `init/service.cpp`, `property_service.cpp` |
| V16 | `composer` | Buffers are not marked as client target: Qualcomm leaves them uncompressed. Screenshots read them with the processor, which compressed ones do not allow. | 278 | Open, MEDIUM: the screenshot first. LOS `android_hardware_qcom_sm8150_display` `gr_utils.cpp` |
| V17 | `screen` | A panel mounted turned is shown sideways. | 18 | Open. AOSP SurfaceFlinger `primary_display_orientation` |
| V18 | `wifid` | Every saved network was called by name in each scan, which tells all near the phone where it has been. | all | Fixed: only one that no scan showed when it was joined. A hidden network saved before this must be joined once more |
| V19 | `wifid` | WPA3's word is sent to supplicants that may not know it (Android 8, 9); no country code is set. | not counted; 48 | Open |
| V20 | `battery` | Fast chargers with a programmable voltage (`online` 2) read as unplugged; Samsung's `OTG` as plugged. | not counted | Fixed. AOSP `BatteryMonitor.cpp`, mainline `tcpm.c` |
| V21 | `sensors` | 10 of the 15 stock phones have the 2.x or AIDL sensor interface, which is not spoken. | 10 of 15 | Open (D130): only the light's tilt is lost |
| V22 | shell vibration | Qualcomm's `qti-haptics` refuses the rumble it is given. | not counted | Open |
| V23 | installer, `init` | A phone in the middle of an Android update (snapshots not merged) is mapped wrongly. | up to 218 | Open: the installer must refuse it |
| V24 | makers' shell scripts | Processor tuning and a few plain writes in them are lost (D63). | 373 | Open: the plain writes and `modprobe` in our own code |
| V25 | `power` | The processor floor is judged by a value that newer kernels change a moment later. | not counted | Open |
| V26 | start pictures (KMS) | The picture may go black between start and shell when the card is closed. | not counted | Open: try on the virtual phone |
| V27 | `init` | Kernels with a filesystem for binder make its devices only in a mount of it; it was never mounted: no driver could be spoken to at all. | 8 of 11 readable stock kernels; every generic kernel 5.4 to 6.12 | Fixed; seen on the virtual phone (kernel 6.6), a fixed part of its test. AOSP `rootdir/init.rc`, kernel `drivers/android/binderfs.c` |
| V28 | `sm`, `binder` | The service manager's codes changed inside Android 15 (first quarterly release) and again in 16: drivers would call the wrong method. | every 15 QPR1 and newer | Fixed: from 15 on the phone's own `libbinder.so` says which. Tested on the encoding only, no such phone has run it. AOSP `IServiceManager.aidl`, `Service.aidl` (15, 15 QPR1, QPR2, 16, QPR1, QPR2) |
| V29 | `vintf`, `sm`, `hwsm` | The driver lists of a phone's own model (`manifest_<sku>.xml`) were not read, nor `override`; a maker's script may name the model after the managers started. | 9 of 15 stock, 3 of them lose core drivers; 162 | Fixed: Android's order, read again when the model's name changes. AOSP `libvintf` `VintfObject.cpp`, `HalManifest.cpp` (10, 13, 16) |
| V30 | `vintf` | Android's own services were called declared though none runs: a driver that asks waits for ever. | 350 name `suspend` | Half fixed: they are no longer called declared (libraries loaded into a program still are). Open: a small wake-lock service of our own (`ISystemSuspend`) for drivers that insist |
| V31 | `init` `vendor.rs` | The linker's name spaces for vendor programs are not exactly Android's: `vndk` misses its own `hw` folder; which are visible differs. | not counted | Open, MEDIUM. AOSP `linkerconfig` `vendordefault.cc` |
| V32 | `init` `devnodes.rs` | `/dev/ashmem<start's number>` was not made; Android's C library opens that name since 10. | 10 and newer | Fixed. AOSP `init/devices.cpp` |
| V33 | `binder` `hidl.rs` | What follows an empty list in a driver's answer was read from the wrong place: libhwbinder writes a 40-byte record of a missing buffer, not among the objects, which was left unread. | every HIDL phone | Fixed in the shared reader; found with the reference phone's Keymaster, its answer is the test |

Audits of these fixes (D141):
- **All:** a manager reads 8 bytes per question to see whether a property changed; the reference phone's start is
  unchanged (`hwsm` serves in 13.0 ms). One reader of the boot line and bootconfig for init, properties and vendor
  scripts. A model's name with a `/` in it is refused, as a file's name is made of it. Binder's nodes are open to all as
  in Android; who may call whom stays the managers' and D147's work. What a phone's library says beats a version number
  (V28); where else a number decides is worth a look.
- **V5:** only a program's first two bytes are read to learn that it is no script (was up to 256 KB). A loader's report
  now counts the same in both kinds of chain, so a maker's service waiting for it starts. A loader can become only
  module loads, sets and writes that its script may ask for itself, with size limits. Better ways: none found.
- **V7:** a phone before Android 11 is asked nothing more. The driver's answer goes through the same checked reader;
  only a declared name is waited for. Better ways: none found.

## Audit of the project's structure, 2026-12-27

| # | Found | Done |
|---|---|---|
| R1 | 72 parts flat in `crates/`: phone programs, apps, PC tools and test helpers mixed | `crates/` in seven groups, `apps/`, `sdk/`, `tools/` (D148), a page in each |
| R2 | An app's code, icon and manifest in different folders | Each app whole in `apps/<name>` |
| R3 | Every part named the others by relative path (over 300 lines) | Named once, in the root Cargo.toml |
| R4 | 119 screenshots, 287 MB, public | Out of the repository but for the README's two; `cargo xtask check` refuses a picture anywhere else |
| R5 | `g1demo`, the first drawing test, long replaced by the renderer and `sim` | Removed (in git's history) |
| R6 | Links to a file that is not there (docs/SECURITY.md) | Corrected |
| R7 | Unused dependencies, forgotten "to do" notes, dead code allowances | None found but generated code's and per-processor ones |
| R8 | Long files: `ui/src/lib.rs` 3491 lines, `shell/src/main.rs` 3083, `render/src/gl.rs` 2931, `init/src/services.rs` 2201, `shell/src/home.rs` 2026 | Open: split by subject, each as its own change with the phone's frame test after it |

## Typing (N1, 2026-12-29)
| # | Found | State |
|---|---|---|
| T1 | A text was set whole for every key: 33 ms at 16 KiB | Closed 12-29: set and painted by paragraphs (`remote::parts`); one paragraph of many KiB is still whole |
| T2 | The edit row over a text of several KiB: about 7 late frames | Closed 12-29 by the same: 0 late of 79 over 13 KiB |
| T3 | The keyboard has no letters with accents and no emoji | Open: a held key offers them |

## Secrets of apps (N1 step 5, 2026-12-30)
- **T4, fixed:** a copy of an app's key stayed in the socket's buffers (shell and app). Packets as short as one with a
  key are wiped after use (`appproto` `forget`).
- **T5, open: an app can draw a pad that looks like the system's** and learn the PIN. It has no network and no way to
  use it on the phone, but it could show or keep it. Next: a mark only the system can show with its own pad.

## One screen flows into the next (D156, 2026-12-30)
| # | Found | State |
|---|---|---|
| W1 | Moving glass made a backdrop for each pane in every frame, and was painted for panes that do not show it | Closed: one shared backdrop, rows beside each other are not behind each other, a moving card is stretched (BENCH.md) |
| W2 | Words that change turned one by one, with a moment without any | Closed: all in one frame, painted first, each into the other in size too |
| W3 | `xtask install` took the factory's dm-verity values when the phone did not answer: this phone's other system was then refused, no screen came | Closed: an install without the phone's own values is refused, nothing written (tried both ways) |
| W4 | Phone health first says "Asking the system…" and has no cards to flow into; its own fade in later | Closed 12-30: asked when Settings opens, and again when the page does |
| W5 | "Back" from Apps uses 14.5 ms of the GPU's 16.7: little room on a phone as slow with more pixels | Open: the panel that leaves is drawn under all the panes on their way |
| W6 | Security: pairs are made of an app's own views in its window, or the shell's own; no app's words reach another's | Nothing found |
| W7 | Scrolled content was shown on whole pixels: uneven steps when slow and at the end of every glide, with every frame on time | Closed 12-30: between pixels while it moves, on a whole one at rest (BENCH.md). Open: a finger held still after a drag leaves the letters up to half a pixel soft until it lifts |
| W8 | One memory of how evenly the panel reports for all touch devices: `lum`'s even swipes made the phone's own panel count as even, and a real finger was then followed in jerks (D151 off) | Closed 12-30: each device its own, and two limits instead of one |
| W9 | A card on its way into a list was cut by that list's edge too early: square corners, no sides | Closed 12-30: a list cuts it only the way it will be cut in the end |
| W10 | Scrolling Phone health takes the GPU 12.5 ms of 16.7 a frame, with or without W7: not much left for a slower phone | Open |
| W11 | A list under a finger is still not wholly even: the panel stalls up to 130 ms, then jumps some 16 pixels (BENCH.md, "A longer mean") | Open, the maintainer comes back to it. Better with a mean of 34 ms. Next: undo the panel's way of reporting (a creep of 1 pixel a report means the finger is ahead) in place of a longer mean |
