# Speed audit · 2026-12-19

What takes the time on the reference phone (s25clone: MT6762V, 4 × Cortex-A53 at 0.9–2.0 GHz, PowerVR GE8320
fixed at 188 MHz, kernel 4.9.190), measured, and what assembly could gain (D5: asm where a measurement shows a
significant gain). Tools: the boot log's timestamps, the shell's frame log, `cargo xtask run speedbench` (new,
dev only: best of several runs on the phone), `perf` on the PC. Nothing here is proven on a second phone.

## 1. Where the time goes

### Start-up (installed system, one boot)
| step | time |
|---|---|
| the maker's loaders, before the kernel (from the kernel's own `bootprof`: preloader 4.5 s, lk 3.6 s, logo 1.0 s) | about 8 s, not Lumen's to change (never-write partitions) |
| kernel until it starts lumen-init | 1.38 s |
| lumen-init: up, /dev, storage, first picture on screen | 0.18 s (first frame 142 ms after init starts) |
| start-up light: 22 frames in 0.7 s, **7 late** | drawn on the processor: 16.2 ms a frame |
| PIN typed to data open | 1.78 s (the PIN stretch, by design: chip chain + Argon2id) |
| data open to the vendor's drivers started | 0.84 s (vendor rules 0.27 s, policy 0.15 s) |
| waiting for the Wi-Fi chip's firmware before wifid **and the shell** are started | **1.4 s** (0.4 s + 1.0 s) |
| shell start to first frame | 0.55 s (GPU firmware 0.2 s, composer 0.2 s) |

### A frame (shell)
- At rest nothing is drawn. Moving frames: toolkit 0.2–0.4 ms, draw 0.5–2 ms of processor, the rest is the GPU.
- A page that appears: toolkit 3.9–4.5 ms + draw 5.5 ms (12 layers painted), then 24 ms in present, and the
  frame is late (33 ms), at any processor frequency (finding 1: the first reading, that frequency was the
  cause, was wrong).
- The first time a page's text shows, draw is 12.2 ms instead of 5.5: about 7 ms of new glyphs.
- PC profile of the shell opening pages 30 times (`perf`, own code only): no function stands out. The largest
  are the frame loop 1.0 %, the renderer's frame 0.6 %, SipHash of the standard hash maps 0.8 %, springs 0.5 %.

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

1. **Processor frequency (built; the audit's first reading was wrong).** The audit first said the late frame at
   every page change came from cores resting at 900 MHz (0 late of 6 with governor `performance`). **That did
   not reproduce:** with the floor built (below) and the frequency logged with every slow frame, opening Phone
   health is late in 20 of 20 tries at a confirmed 2001 MHz, under `schedplus` and under `performance` alike
   (toolkit 3.9, draw 5.7, present 24 ms; 12 layers painted, 18 composed). The cause is the frame itself: 9.6 ms
   of processor work and then 12 layers for the GPU in one frame. **Fixed in the renderer:** its room for
   painting ahead (D36) counted GPU work only, so the frame in which the toolkit built the page also painted the
   page's hidden layers. Processor time the frame has already used (told by the shell, `Renderer::used`, plus
   the renderer's own) now comes off that room; the layers are painted in the next frames, as meant. On the
   reference phone: opening Phone health **0 late in 8** (before: 8 in 8); over 21 more changes (protection
   pages, Settings and Hello opened and closed) 1 late frame (a page of long text shown the first time: 1
   layer painted, draw 6.4 ms; open).
   What the floor does give, measured: the start-up light **7 late frames of 22 -> 2**; a new page's toolkit
   time 4.5 -> 3.9 ms. Built: `power::Floor` has three levels (rest; the busy floor while frames are made; the
   top from a touch until 300 ms after the last one), the loop wakes to lower it, and `power::TopHold` holds the
   top while init's start-up light plays and while a PIN is checked. Backends as before (cpufreq's
   `scaling_min_freq`, or the vendor's limit owner where the kernel ignores that); the shell logs which one it
   found, or that none can be held. Proven on the reference phone only.
2. **The shell starts after the Wi-Fi chip is ready.** In the boot log 1.4 s pass between the vendor's
   drivers being started and wifid and the shell being started, filled by the Wi-Fi chip's firmware load; the
   shell needs no Wi-Fi to draw. If the order in init is the cause (read from the log, not yet from the
   code), starting the shell when the display's services are up shows the lock screen about 1.4 s sooner.
   Not assembly: start order.
3. **The start-up light is drawn too slowly** (16.2 ms a frame: 7 of 22 frames late; the first picture takes
   126 ms). **Assembly candidate A.** It is our own per-pixel arithmetic (`glow::light`, `glow::base`: floats,
   gamma tables, one pixel at a time). NEON does four pixels at once; a 3–4× gain is usual for such loops,
   which would put a frame near 5 ms and the first picture near 40 ms. Not measured yet: an estimate.
4. **Glyphs** (7 ms the first time a page of text shows). **Assembly candidate B.** The rasterizer's last pass
   (running sum of coverage, absolute value, clamp to a byte: `text::raster::Raster::finish`) is the textbook
   NEON loop; lines and curves stay Rust. Expect the glyph cost down by a third to a half, not more: the
   outline walk is the rest. Before that, cheaper: draw the glyphs of a page that is about to show over
   several frames (the stashed renderer change does this).
5. **SHA-256 at 103 MiB/s on a chip that has SHA-2 instructions.** They give about ten times that. Used where
   Lumen's own programs hash: app installs, image and update checks, the bridge's read-back. **Not ours to
   write (D16):** crypto is never self-written, so this is a choice of verified implementation, not an
   assembly task. The kernel's own (`AF_ALG`) is not offered by this kernel, so it is no generic way either.
   **DECISION**: a verified SHA-2 with the ARMv8 path, picked by HWCAP at run time, when one can be pinned.
6. **Argon2id at 291 MiB/s.** The same rule (D16, D51): a pinned implementation with a NEON BLAKE2b would
   raise the memory a guess must fill in the same time, which is security, not speed for the owner (the PIN
   wait is set by calibration, not by this). **DECISION** with 5.
7. **Text layout, 1 µs a character**, and the toolkit's 4.5 ms for a new page: algorithm, not assembly. A
   page's strings are each laid out once (cached after), with kerning looked up per pair. The standard
   hash maps (SipHash) are the largest single item in the shell's own profile: the id hasher the renderer
   already has (`render::IdHasher`) fits the toolkit's maps too.
8. **Not worth assembly:** copies and fills (libc's assembly already, 1.3–7 GiB/s), Ed25519 and ML-DSA checks
   (under 1 ms each, once per install), scene bookkeeping (BENCH D43), PNG (dev only).

## 3. Seen on the way, not speed of our code
- The kernel is started with `slub_debug=OFZPU page_owner=on`: debugging of every kernel allocation, which
  costs time and memory in all kernel work. Where the line comes from (the boot image's header, which Lumen
  writes, or the maker's loader) is **not checked yet**.
- The kernel's command line says `androidboot.bootreason=kernel_panic` on a normal restart through `lum
  reboot`: how the phone is restarted should be looked at.
- `androidboot.verifiedbootstate=orange` is on the command line: the fact Phone health's "Checked start" lacks
  (through the vendor edge, D78).
- The GPU's single 188 MHz step (HARDWARE.md, task K4) stays the largest limit on drawing; nothing in this
  audit changes it.

## 4. Order proposed
1 is built; next the late frame of a new page (H1), 2 (start order), then candidate A (start-up light in NEON, with the Rust
loop kept as the generic path and the check that both give the same picture), then B. 5 and 6 wait for a
verified implementation.

## 5. Done since the audit (2026-12-19, reference phone only)
| item | before | after |
|---|---|---|
| a new page (finding 1) | 8 late frames in 8 | 0 in 8 (paint-ahead room counts processor time) |
| shell start (finding 2, D112) | input ready 2.55 s after the data opens | 1.35 s: the shell starts with the service managers, not behind Wi-Fi's helper; every service's directories are made first, so the shell still watches wifid's status |
| start-up light, a frame (finding 3) | 16.2 ms, 7 late of 22 | 9.0 ms (12.2 with the ripple far out), **0 late of 22**: only the pixels the light reaches are worked out. Plain Rust; no assembly was needed |
| first picture of a start (finding 3) | 118 ms to draw, shown 142 ms after init starts | 54 ms, shown after **48 ms**: the halo from a table, rows it does not reach filled |
| the kernel's `slub_debug`, `page_owner` (section 3) | suspected cost | none: they come from the stock device tree's `bootargs`, and this kernel is built without slab debugging (no debug attributes under /sys/kernel/slab, caches merged) |

Both drawing changes are held to the every-pixel version by tests (at most one step of a colour off).
| the first showing of a page after a start (finding 4) | 1 late frame at every start (Settings opened the first time) | **0 in 3 fresh starts** with every page opened once, 0 in 24 changes after: text is laid out and its glyphs drawn only for the layers a frame paints, and the room for painting ahead counts the renderer's own processor cost per layer (0.3 ms painted, 0.1 ms composed), read again before each layer |

Still open: SHA-2 and Argon2 (5, 6), text layout and SipHash (7), `bootreason=kernel_panic` after a normal
restart. The glyph pass in assembly (candidate B) is no longer needed for a frame to be on time.

## 5. Second audit, 2026-12-27
Tool: `cpuprof` (dev only) samples every process and the kernel on the phone while it is used; `tools/cpuprof/names.py`
names the functions. Numbers: BENCH.md, "Second speed audit". Reference phone only.

**Where the time goes in use** (apps opened and closed, switcher, Settings): shell 45 %, the maker's composer 25 %,
one app 12 %, all the rest under 4 % each. In the shell most is the kernel and the maker's GL driver; its own code
is about a quarter of its share. So assembly cannot make moving frames much cheaper; it makes text that appears,
living type, icons and the start-up quicker.

**Done**
- *Hash maps.* The toolkit's and renderer's maps used SipHash. Now a keyed multiply with secrets drawn in each
  process (`render::fast`): apps choose some of the keys, so a hash without a secret would let one app stall the
  shell. A first version spread ids badly with some secrets; a test over hundreds of them now guards that.
- *Fewer allocations* in a rebuild; springs at rest are no longer worked out.
- *Drivers that log without end.* An accelerometer library wrote about 50 lines a second, each through init into
  the kernel's log. Each tag now has a budget (10 lines per 10 s, 100 for warnings and errors) and what is left out
  is counted. Init's share of busy time 4.2 % -> 0.5 %. Holds for any maker's driver.
- *Assembly:* start-up light and sky at four pixels a step, glyph coverage, edges, curves, font deltas.

**Tried, no gain, taken out:** measuring each box once per layout (0.62 ms either way).
**Looked at, not worth assembly:** springs (0.013 ms a frame in all), text layout (1 us a character, only for text
not seen before), PNG (dev only), hashing and PIN stretch (crypto, D16).
**Open:** memory management is still about 30 % of a rebuild; the vendor's composer and the GPU bound moving frames.

## 6. A page's build, 2026-12-27
Bench: `cargo test --release -p shell page_build -- --ignored --nocapture` (two pages of 20 rows, 120 texts); also
built for arm64 and run on the reference phone.

| | PC before | PC after | phone before | phone after |
|---|---|---|---|---|
| another page | 480 us | 267 us | 3.8 ms | 2.8 ms |
| one word changed | 260 us | 200 us | 2.5 ms | 2.4 ms |

**Done:** a view keeps what it measured to for the layout under way (each level of a page measured all below it again:
a text 8 times); keyed by width alone, height never matters. Texts measured stay known for some screens (32 KiB,
twice), so a page gone back to measures nothing. Two sorts looked a hash up at every comparison: once a layer now.
In use on the phone the slowest toolkit frame of the notes example went from 3.7 to about 3.4 ms only (it holds
more than the build); 0 late of 1,401 frames.
**Tried, not taken:** an allocator of our own in place of musl's: 2.4 and 1.95 ms, 15 to 19 % less. It would take the
heap's hardening from the process that holds the maker's GL driver and every app's bytes (D90).
**Looked at, put off:** build only the part of a page that changed. One word still costs almost a whole page (2.4 ms on
the phone, of a 16.7 ms frame, once per change). A profile of that case (callgrind, PC) has no hot spot: flattening
16 %, layout 15 %, views 14 %, weights 7 %, lists 7 %, the rest comparing and memory. Only keeping whole subtrees from
one build to the next would help, a redesign of the toolkit's core. Worth it when a page misses a frame by it; none
in the measured runs did. Small and safe meanwhile: `rebuild` copies each layer's old paint only to compare it.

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

**The switcher's late frame (B58).** Traced frame by frame: during the push from the home the GPU drew almost nothing (1 ms
a frame), yet 89 layers waited; 53 were then painted in the frames that moved the cards (21 ms of GPU time in one).
Painting ahead stopped at the first layer that did not fit. Now what fits behind it is painted: 97 layers ahead during
the push. The gain is for every page that waits, not only the cards.
Audit (D141). Speed: above, nothing for assembly. Flow: one counter less. Security: a page with one huge hidden layer
can no longer hold up what the system paints ahead; a big layer still gets its turn after 30 frames, however many small
ones come (test). Better ways: a flat colour needed no
texture as big as the screen; it takes 16 texels now, 4.3 MiB less in every state (B59). Audit of that: nothing else.
