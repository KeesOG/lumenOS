# Speed audit · 2026-12-19

What takes the time on the reference phone (s25clone: MT6762V, 4 × Cortex-A53 at 0.9–2.0 GHz, PowerVR GE8320 fixed at
188 MHz, kernel 4.9.190), and what assembly could gain (D5: asm where a measurement shows a significant gain). Tools:
the boot log's timestamps, the shell's frame log, `cargo xtask run speedbench` (dev only: best of several runs on the
phone), `perf` on the PC. Nothing here is proven on a second phone. Numbers in sections 1 and 2 are from that day;
what was done since is marked there and listed from section 5 on.

## 1. Where the time goes

### Start-up (installed system, one boot)
| step | time |
|---|---|
| the maker's loaders, before the kernel (kernel's `bootprof`: preloader 4.5 s, lk 3.6 s, logo 1.0 s) | about 8 s, not Lumen's to change (never-write partitions) |
| kernel until it starts lumen-init | 1.38 s |
| lumen-init: up, /dev, storage, first picture on screen | 0.18 s (first frame 142 ms after init starts) |
| start-up light: 22 frames in 0.7 s, **7 late** | drawn on the processor: 16.2 ms a frame |
| PIN typed to data open | 1.78 s (the PIN stretch, by design: chip chain + Argon2id) |
| data open to the vendor's drivers started | 0.84 s (vendor rules 0.27 s, policy 0.15 s) |
| waiting for the Wi-Fi chip's firmware before wifid **and the shell** are started | **1.4 s** (0.4 s + 1.0 s) |
| shell start to first frame | 0.55 s (GPU firmware 0.2 s, composer 0.2 s) |

### A frame (shell)
- At rest nothing is drawn. Moving frames: toolkit 0.2–0.4 ms, draw 0.5–2 ms of processor, the rest is the GPU.
- A page that appears: toolkit 3.9–4.5 ms + draw 5.5 ms (12 layers painted), then 24 ms in present: late (33 ms), at
  any processor frequency (finding 1).
- The first time a page's text shows, draw is 12.2 ms: about 7 ms of new glyphs.
- `perf` on the PC, the shell opening pages 30 times: no function stands out. The largest: the frame loop 1.0 %,
  SipHash of the standard hash maps 0.8 %, the renderer's frame 0.6 %, springs 0.5 %.

### Processor-heavy parts (`speedbench` on the phone, 2.0 GHz)
| part | time | rate |
|---|---|---|
| copy one frame (4.3 MiB) | 2.5–3.3 ms | 1.3–1.7 GiB/s (libc's own assembly) |
| fill one frame | 0.6 ms | 7 GiB/s |
| SHA-256 of 8 MiB (libcrux, portable) | 77.8 ms | **103 MiB/s**; the chip has SHA-2 instructions (`sha2` in /proc/cpuinfo), unused |
| Ed25519 verify | 0.50 ms | |
| ML-DSA-87 verify | 0.83 ms | |
| Argon2id, 64 MiB, 1 pass (portable) | 220 ms | 291 MiB/s |
| draw 95 glyphs at 26 px / 58 px | 1.12 / 2.00 ms (coverage sum in NEON, D129) | 12 / 21 µs a glyph |
| lay out a 190-character paragraph | 0.19 ms | 1.05 µs a character |
| open a font | 0.50 ms | |
| start-up light, the whole picture | 126 ms | |
| start-up light, one moving frame | **16.2 ms** | a 60 Hz frame is 16.7 ms |
| PNG of one frame (dev tool) | 103 ms | |

## 2. Findings, largest gain first

1. **Late frame at every new page (fixed), and the processor's frequency (floor built).** The first reading, that
   cores resting at 900 MHz caused the late frame, was wrong: it was late in 20 of 20 tries at a confirmed 2001 MHz.
   The cause was the frame itself: 9.6 ms of processor work, then 12 layers for the GPU. The renderer's room for
   painting ahead (D36) counted GPU work only. Processor time the frame has already used (`Renderer::used`, plus the
   renderer's own) now comes off that room, and the layers are painted in the next frames. Opening Phone health: 8
   late in 8 -> **0 in 8**. The frequency floor does help elsewhere: start-up light **7 late frames of 22 -> 2**, a
   new page's toolkit time 4.5 -> 3.9 ms. `power::Floor` has three levels: rest, the busy floor while frames are made,
   and the top from a touch until 300 ms after the last one. `power::TopHold` holds the top while the start-up light
   plays and while a PIN is checked. Backends: cpufreq's `scaling_min_freq`, or the vendor's limit owner where the
   kernel ignores that; the shell logs which one it found, or that none can be held. Proven on the reference phone
   only.
2. **The shell starts after the Wi-Fi chip is ready (fixed, D112).** 1.4 s passed on the Wi-Fi chip's firmware load,
   which the shell does not need. A matter of start order, not assembly.
3. **The start-up light is drawn too slowly (fixed).** Our own per-pixel arithmetic (`glow::light`, `glow::base`).
   Assembly candidate A.
4. **Glyphs: 7 ms the first time a page of text shows (fixed, section 5).** Assembly candidate B: the rasterizer's
   last pass (`text::raster::Raster::finish`).
5. **SHA-256 at 103 MiB/s on a chip that has SHA-2 instructions**, which give about ten times that. It is used for app
   installs, image and update checks and the bridge's read-back. Crypto is never self-written (D16), and this kernel
   does not offer its own (`AF_ALG`). **DECISION**: a verified SHA-2 with the ARMv8 path, picked by HWCAP at run time,
   when one can be pinned.
6. **Argon2id at 291 MiB/s.** Same rule (D16, D51). A pinned implementation with a NEON BLAKE2b would raise the memory
   a guess must fill in the same time: security, not speed for the owner (calibration sets the PIN wait). **DECISION**
   with 5.
7. **Text layout, 1 µs a character, and SipHash in the toolkit's maps**: algorithm, not assembly. The hash maps are
   done (second audit).
8. **Not worth assembly:** copies and fills (libc's assembly already), Ed25519 and ML-DSA checks (under 1 ms each,
   once per install), scene bookkeeping (BENCH D43), PNG (dev only).

## 3. Seen on the way, not speed of our code
- The kernel's command line has `slub_debug=OFZPU page_owner=on`. No cost: it comes from the stock device tree's
  `bootargs`, and this kernel is built without slab debugging (no debug attributes under /sys/kernel/slab, caches
  merged).
- `androidboot.bootreason=kernel_panic` after a normal restart through `lum reboot`: how the phone is restarted should
  be looked at. Open.
- `androidboot.verifiedbootstate=orange` is on the command line: the fact Phone health's "Checked start" lacks
  (through the vendor edge, D78).
- The GPU's single 188 MHz step (HARDWARE.md, task K4) stays the largest limit on drawing.

## 4. Order proposed
Findings 1 to 4 are done (section 5). 5 and 6 wait for a verified implementation.

## 5. Done since the audit (2026-12-19, reference phone only)
| item | before | after |
|---|---|---|
| a new page (finding 1) | 8 late frames in 8 | 0 in 8 |
| shell start (finding 2, D112) | input ready 2.55 s after the data opens | 1.35 s: the shell starts with the service managers; every service's directories are made first, so it still watches wifid's status |
| start-up light, a frame (finding 3) | 16.2 ms, 7 late of 22 | 9.0 ms (12.2 with the ripple far out), **0 late of 22**: only the pixels the light reaches are worked out, in plain Rust |
| first picture of a start (finding 3) | 118 ms to draw, shown 142 ms after init starts | 54 ms, shown after **48 ms**: the halo from a table, rows it does not reach filled |
| the first showing of a page after a start (finding 4) | 1 late frame at every start | **0 in 3 fresh starts** with every page opened once, 0 in 24 changes after: text is laid out and drawn only for the layers a frame paints, and the paint-ahead room counts the renderer's processor cost per layer (0.3 ms painted, 0.1 ms composed), read again before each layer |

Tests hold both drawing changes to the every-pixel version (at most one step of a colour off).

Still open: SHA-2 and Argon2 (5, 6), text layout (7), `bootreason=kernel_panic` after a normal restart.

## 5. Second audit, 2026-12-27
Tool: `cpuprof` (dev only) samples every process and the kernel on the phone while it is used;
`tools/cpuprof/names.py` names the functions. Numbers: BENCH.md, "Second speed audit". Reference phone only.

**Where the time goes in use** (apps opened and closed, switcher, Settings): shell 45 %, the maker's composer 25 %,
one app 12 %, all the rest under 4 % each. Most of the shell's share is the kernel and the maker's GL driver; its own
code is about a quarter. So assembly cannot make moving frames much cheaper; it speeds up text that appears, living
type, icons and the start-up.

**Done**
- *Hash maps.* SipHash is replaced by a keyed multiply with secrets drawn in each process (`render::fast`). Apps
  choose some of the keys, so a hash without a secret would let one app stall the shell. A test over hundreds of
  secrets guards how well ids spread.
- *Fewer allocations* in a rebuild; springs at rest are no longer worked out.
- *Drivers that log without end.* An accelerometer library wrote about 50 lines a second into the kernel's log. Each
  tag now has a budget (10 lines per 10 s, 100 for warnings and errors) and what is left out is counted. Init's share
  of busy time 4.2 % -> 0.5 %. Holds for any maker's driver.
- *Assembly:* start-up light and sky at four pixels a step, glyph coverage, edges, curves, font deltas.

**Tried, no gain, taken out:** measuring each box once per layout (0.62 ms either way).

**Looked at, not worth assembly:** springs (0.013 ms a frame in all), text layout (1 us a character, only for text not
seen before), PNG (dev only), hashing and PIN stretch (crypto, D16).

**Open:** memory management is still about 30 % of a rebuild; the vendor's composer and the GPU bound moving frames.

## 6. A page's build, 2026-12-27
Bench: `cargo test --release -p shell page_build -- --ignored --nocapture` (two pages of 20 rows, 120 texts); also
built for arm64 and run on the reference phone.

| | PC before | PC after | phone before | phone after |
|---|---|---|---|---|
| another page | 480 us | 267 us | 3.8 ms | 2.8 ms |
| one word changed | 260 us | 200 us | 2.5 ms | 2.4 ms |

**Done:** a view keeps what it measured to for the layout under way, keyed by width alone (before, a text was measured
8 times). Texts measured stay known for some screens (32 KiB, twice), so a page gone back to measures nothing. Two
sorts look a hash up once a layer, not at every comparison. In use on the phone the slowest toolkit frame of the notes
example went from 3.7 to about 3.4 ms only; 0 late of 1,401 frames.

**Tried, not taken:** an allocator of our own in place of musl's: 2.4 and 1.95 ms, 15 to 19 % less. It would take the
heap's hardening from the process that holds the maker's GL driver and every app's bytes (D90).

**Looked at, put off:** building only the part of a page that changed. One word still costs almost a whole page (2.4
ms on the phone, once per change). The profile (callgrind, PC) has no hot spot: flattening 16 %, layout 15 %, views 14
%, weights 7 %, lists 7 %, the rest comparing and memory. Only keeping whole subtrees between builds would help, a
redesign of the toolkit's core; worth it when a page misses a frame by it, and none in the measured runs did. Small
and safe meanwhile: `rebuild` copies each layer's old paint only to compare it.

## Part 6: the whole-system audit (2026-12-27, AUDIT.md "Audit 2026-12-27")
Reference phone, no PIN, kernel clock; processor time in ms a second with the home on and its sky moving.

| | before | after |
|---|---|---|
| shell started | 3.61 s | 2.18 s |
| home drawn | 4.42 s | 2.90 s |
| the maker's composer process | 86 | 61 |
| sensors | 29 | 21 |
| init | 11 | 7 |
| shell | 125 | 135 (the sky's steps; not less, two runs) |
| late frames, all in the switcher | 1 to 3 of 1140 | 0 of 4219 (B58) |

What gave the start-up: a pattern's fixed ends compared before the state machine (B1), one piece of work a turn (B2),
the maker's set-up beside the PIN screen instead of after it (B48).

**The switcher's late frame (B58).** Painting ahead stopped at the first layer that did not fit, so 53 layers were
painted in the frames that moved the cards (21 ms of GPU time in one). Now what fits behind it is painted: 97 layers
ahead during the push from the home. This helps every page that waits. Audit (D141). Speed: nothing for assembly.
Flow: one counter less. Security: a page with one huge hidden layer can no longer hold up what the system paints
ahead; a big layer still gets its turn after 30 frames, however many small ones come (test). Better ways: a flat
colour takes 16 texels now instead of a screen-sized texture, 4.3 MiB less in every state (B59).
