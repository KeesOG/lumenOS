# Benchmarks (date · commit · device · numbers). Newest last.

Unless a section says otherwise: the reference phone (s25clone, PowerVR GE8320 at 188 MHz, 720×1560 at 60 Hz, so 16.7
ms a frame), the composer path, times in ms. "Late" is a frame over 20 ms. `--finish` ends each frame with `glFinish`,
so "draw" is then GPU time.

## G1.1 fbdev + GLES readback (2026-12-12, after 533e097, s25clone GE8320 + mtkfb; host Intel UHD 630 Mesa 26.3)
`g1demo` home scene, 720×1560, 18 instanced cards + gradient pass (2 draw calls). p50 ms, warm-up excluded.

| Device | readback mode | draw | readback | copy→fb | present | frame | fps |
|---|---|---|---|---|---|---|---|
| s25clone | sync glReadPixels | 0.30 | 20.95 | 2.61 | 9.20 | 33.06 | 30.2 |
| s25clone | PBO async (map uncached) | 0.29 | 40.93 | 2.38 | 5.98 | 49.60 | 20.2 |
| host | PBO, memory display | 0.03 | 0.80 | 0.57 | 0 | 1.78 | 290 |

The driver detiles 4.5 MB on every readback (~215 MB/s), and a mapped PBO is uncached. mtkfb has no FBIOGET_DMABUF
(EINVAL), so fbdev + GPU is capped near 30 fps. The fix is zero copy (G1.2).

## M2 native boot (s25clone, 2026-12-13, recovery image, kernel 4.9 stock)
| step | time |
|---|---|
| kernel → /init (lumen-init) | 1.35 s |
| init: mounts + /dev (266 nodes) + bcb + bridge started | 34 ms |
| USB gadget ready | 1.38 s |
| splash on screen (CPU, fbdev) | 1.64 s |
| bridge push / pull | 12.1 MB/s (8 MB, 16 KiB frames) |
| init storage: LP parse + 3 dm maps + 3 ro mounts | 23-24 ms (done at 1.39-1.40 s) |
| init vendor env: 555 properties + APEX binds + ld.config | 6 ms |

## G1 on native Lumen (2026-12-13, s25clone, recovery image; same g1demo as G1.1, p50 ms)
Sync glReadPixels: draw 0.30, readback 33.10, copy 2.62, present 14.27, frame 50.36, 20.0 fps (g1-native.png). Slower
than under Android (30.2 fps); cause not measured. The CPU sat at 900 of 2001 MHz with nothing boosting it. Not
chased, because G1.2 removes the readback.

## G1.2 A: dma-buf render target on fbdev (2026-12-13, s25clone, Lumen on boot, 300 frames, p50 ms)
"wait" = glFinish (serial) or the previous frame's fence (pipelined); for readback it is glReadPixels.

| Scene | target | draw | wait | copy→fb | present | frame (p95) | fps |
|---|---|---|---|---|---|---|---|
| demo | readback | 0.30 | 33.16 | 2.63 | 14.29 | 50.36 (50.62) | 19.8 |
| demo | dma-buf, serial (glFinish) | 0.29 | 23.09 | 2.72 | 7.40 | 33.57 (33.82) | 29.7 |
| demo | dma-buf ×2, pipelined (fences) | 0.35 | 8.69 | 2.87 | 8.04 | 16.80 (33.86) | 48.5 |
| clear | readback | - | 16.81 | 2.61 | 13.96 | 33.57 (33.80) | 31.3 |
| clear | dma-buf ×2, pipelined | - | 0.79 | 3.71 | 12.11 | 16.79 (16.98) | 59.5 |

Legacy ION ion_mm_heap (id 10), pitch 2944 = fb pitch (one memcpy). CPU 900 MHz; GPU at its one listed OPP (376 MHz,
"real" 188 MHz; pinning it changed nothing: 48.4 fps). The demo scene is GPU fill-bound; the path itself holds 60.

## G1.2 B4: composer HAL, zero copy (2026-12-13, s25clone, Lumen on boot, p50 ms)
The GPU renders into 3 vendor-allocator buffers and the vendor composer@2.1 scans them out as one DEVICE layer.
"present" = waiting for the previous frame on the glass + the command batch.

| Scene | frames | draw | present | copy | frame (p95) | fps | validate skipped | client-composed |
|---|---|---|---|---|---|---|---|---|
| demo | 300 | 0.41 | 16.39 | 0 | 16.83 (33.92) | 48.4 | 299/300 | 0 |
| clear | 600 | - | 16.58 | 0 | 16.79 (17.14) | 59.6 | 599/600 | 0 |

No CPU copy and no fbdev flip any more (G1.2 A spent 2.9 ms on the copy and 8–12 ms on the flip). The demo is still
GPU fill-bound. Frame: g1-2-composer.png.

## G2 groundwork: where the demo's GPU time goes (2026-12-13, s25clone, GPU 188 MHz, composer path, 300 frames)
`g1demo --scene bg|cards|cached`; the two `g2` rows are 600 frames.

| Scene | what is drawn each frame | frame p50 (p95) | fps |
|---|---|---|---|
| demo | background shader (2 `exp` glows / pixel) + 18 SDF cards with shadows | 16.81 (34.02) | 48.5 |
| bg | background shader only | 16.81 (17.05) | 59.6 |
| cards | clear + the 18 cards | 16.80 (17.09) | 59.6 |
| cached | background drawn once into a texture, copied each frame + the 18 cards | 16.79 (17.13) | 59.4 |
| g2 (renderer, D30) | backdrop + 18 cards from cached layers, cards moved by placement | 16.80 (17.10), max 17.38 | 59.2 |
| g2 minimal | same, D23 Minimal | 16.80 (17.13), max 17.32 | 59.3 |

The budget at 188 MHz is about two rich full-screen passes. Copying a cached texture instead of shading the background
again brings the same picture to vsync, with 1 late frame in 300 (g2-cached-bg.png). The g2 renderer dropped no frame,
with 19 layer paints in total.

## G2.2: partial redraw (2026-12-13, s25clone, composer path, 600 frames, `--finish`: draw = GPU time)
| Scene | redraw | draw (GPU) p50 (p95) | screen drawn | fps |
|---|---|---|---|---|
| g2, one card floating | whole frame | 8.13 (8.27) | 100 % | 59.1 |
| g2, one card floating | buffer age + damage | 3.83 (4.33) | 25.1 % | 59.2 |

## G2.3: shadow layers (2026-12-13, s25clone, composer path, 600 frames)
| Scene | draw (GPU, `--finish`) p50 (p95) | frame max | paints | fps |
|---|---|---|---|---|
| g2, all tiles float + lift, whole frames | 10.67 (10.92) | 18.36 | 37 | 58.9 |
| g2, one card moving, partial | 4.87 (5.35) | - | 37 | 58.9 |

## G2.4: occlusion (2026-12-13, s25clone, composer path, 600 frames, `--finish`, GPU at OPP 0)
| Scene | compose | quads | draw (GPU) p50 |
|---|---|---|---|
| g2 home | uncut | 37 | 10.70 |
| g2 home | cut around covers, a draw per piece (dropped) | 255 | 12.36 |
| g2 home | cut around covers, batched (dropped) | 245 | 11.40 |
| g2 home + opaque app window | hidden layers left out (kept) | 1 | 4.99 |

## G2.5: text (2026-12-13, s25clone, composer path, 600 frames)
| Scene | draw (GPU, `--finish`) p50 (p95) | frame max | fps |
|---|---|---|---|
| g2 + clock, date, 16 tile labels (18 text layers), all moving | 11.49 (11.69) | 17.44 | 58.6 |
| same, one card moving, partial | 5.39 (5.77) | 17.75 | 58.6 |

CPU: 118 glyphs (Inter, 22–120 px) laid out and rasterized in 2.53 ms (PC 0.59 ms).

## G2.6: shared layer pages (2026-12-13, s25clone, composer path, 600 frames)
| Case | before | after |
|---|---|---|
| frame repainting 16 tiles (CPU + GPU, `--repaint --finish`), max | 33.50 ms (drop) | 15.50 ms |
| first frame, 55 layer paints (CPU) | 141–174 ms | 34 ms |
| home screen compose (GPU, `--finish`) p50 | 11.49 ms | 10.91 ms |
| one card moving, partial (GPU) p50 | 5.39 ms | 5.36 ms |

`--repaint` over 600 frames: 59.3 fps, worst frame 18.7 ms.

## G3.2: opening a full-screen window (2026-12-13, s25clone, GPU 188 MHz, composer path)
`shell --script --finish` (GPU time per frame); `g1demo --scene g2 [--repaint] [--finish] --frames 600`.

| | before | after |
|---|---|---|
| GPU, frame that opens the window | 44.1 ms | 11.8 ms (paint only; composed from the next frame) |
| GPU, frames while the window fades in | 14.3 ms | 12.6 ms |
| late frames per scripted run (open, close, fling) | 3 (max 34–46 ms) | 0 in 3 of 4 runs (1: clock repaint mid-fade, 33 ms) |
| same, cards drawn directly (D33, withdrawn by D34): fade frames | | 16.8–24 ms |
| G2 home compose (GPU) p50 | 10.91 ms | 10.19 ms |
| G2 16-tile repaint frame (CPU + GPU) max | 15.50 ms | 14.34 ms |
| G2 home fps (600 frames) | 59.2 | 59.4 |

## G3.3: scrolling a 500-message list (2026-12-13, s25clone, GPU 188 MHz, composer path)
`shell --script [--finish]`: open Mail, two flicks up its lazy list, close, fling a tile. 3 runs without `--finish`.

| | first try | after |
|---|---|---|
| damage per scroll frame | whole screen | the viewport (640x1268) |
| GPU per scroll frame (`--finish`) | 13.5 ms | 7.7–10 ms |
| lazy rebuild (CPU, new rows: view + layout + diff) | 5.7–6.4 ms | ~1 ms (text measured once, kept) |
| `Ui::frame` while gliding (CPU) | 0.25 ms | 0.25 ms |
| late frames while scrolling | every frame (33 ms) | 0 |

## G3.4: group layers for fading subtrees (D35) (2026-12-13, s25clone, GPU 188 MHz, composer path)
`shell --script [--finish]`: the G3.3 script. 3 runs without `--finish`, 3 with (GPU per frame); none late.

| | G3.3 | groups (D35) |
|---|---|---|
| window open, members painted (first frame, paced on its own fence) | | 27.8 ms (36 painted) |
| next frame: group painted from them at opacity 0 | | 13.0 ms (1 painted, 17 composed) |
| fade-in frames | 16 ms, 91 composed | 10.8 ms, 56 composed (home + group) |
| 3 frames after it (each buffer repaired) | | 8.8 ms, 12 composed (whole group covers the home); split into members: 13.4–14.7 ms, 47 composed |
| close: group painted (nothing changes on screen) / fade-out | | 13.7 ms (0 composed) / 10.8 ms, 56 composed |
| late frames, whole script | 9 (open) | 0 (max 17.4 ms) |

## G3.6–G3.7: press feedback, painting ahead (D36) (2026-12-13, s25clone, GPU 188 MHz, composer path)
`cargo xtask run shell -- --script --seconds 13` (tap Mail, two list flings, tap to close, fling a tile), frames while
moving. With press feedback, fading a snapshot of leaving groups and sinking only controls: 1 late, 33.6 ms (the
opening frame, 36 layers painted). With painting ahead within 0.6 screen a frame (G3.7, D36): **0 late in 5 runs**,
max 17.3–17.4 ms. Dropped: the whole window sinking and leaving groups repainted each frame (12 late).

## A5 step 1: an app's own surface, CPU drawn (D65) (2026-12-14, s25clone, GE8320, composer path)
`cargo xtask run shell -- --play Bounce --watch --seconds 10`: open Bounce (own 638×829 surface), three taps, close.
475 frames presented by the app in ~8 s (one per screen frame), 0 late in 3 runs (max 17.2 ms). The upload was
replaced by step 1b.

## A5 step 1b: zero-copy CPU surface (D66) (2026-12-14, s25clone, GE8320, legacy ION heap 10)
Same build and scene, `--finish`, per screen frame while Bounce runs.

| path | CPU in `frame()` | GPU (glFinish) | total |
|---|---|---|---|
| copy (sealed memfd + glTexSubImage2D, D65) | 4.9 ms | 4.5 ms | 9.4 ms |
| zero-copy (dma-buf imported as a texture, D66) | 0.35 ms | 4.9 ms | 5.2 ms |

3 runs without `--finish`: 475/475/464 frames presented, 0 late (max 17.2 ms).

## L1: live home sky (D74) (2026-12-16, s25clone, GE8320 at 188 MHz, composer path)
`shell --seconds 12 --awake --finish` on the home; one step = the sky repainted and the screen recomposed (59 layers).

| sky paint | GPU per step (glFinish) | frames |
|---|---|---|
| full resolution, every frame | 32.7 ms | 20 fps: every frame late |
| 4 px per texel (a sixteenth), 20 steps a second | 9.0 ms | 0 late, 20 steps a second, idle between |

The sky steps only after the UI was still for two frames; a step on top of a window opening cost 5 late frames a run.
With that rule (`--script --seconds 13`, 40 runs) a single late frame shows now and then with or without the sky (sky
on 3/24, off 1/16), never within 450 ms of a sky step. Open (watch). Still home, untouched: 510 frames in 40 s (the
sky's 20 s after start plus its ease-out), then none.

## D43 / audit P1: scene bookkeeping per frame (2026-12-16, `scenebench`, no GPU; s25clone MT6765 + host i7)
`History::clip` (= `Scene::record` + `damage`) per frame, p50 / p99 µs. Scene: background, clipped list rows, groups
of 10 (10%), one moving card. `1 card` = one layer moves; `scroll` = every row moves 3 px. Run:
`cargo run --release -p scenebench` (host), `cargo xtask run scenebench` (phone).

| layers | frame | phone before | phone after | host before | host after |
|---|---|---|---|---|---|
| 100 | 1 card | 216 / 286 | 48 / 100 | 19 / 50 | 5 / 14 |
| 100 | scroll | 79 / 115 | 62 / 104 | 18 / 48 | 6 / 22 |
| 1000 | 1 card | 8184 / 8363 | 347 / 636 | 1258 / 1385 | 54 / 116 |
| 1000 | scroll | 6405 / 6594 | 419 / 813 | 1255 / 1442 | 58 / 125 |
| 5000 | 1 card | 233244 / 234452 | 4322 / 6283 | 33028 / 34140 | 258 / 444 |
| 5000 | scroll | 236320 / 237837 | 5982 / 7598 | 41005 / 42756 | 284 / 468 |

Before, every lookup scanned the layers (O(n²) a frame); now lookups go through an index and the cost is linear.

## K1 step 2: a change of style, painting ahead by what a frame can do (D36) (2026-12-19, s25clone, GE8320, composer path)
Settings open, Appearance tapped (every colour on the screen changes). GPU time per frame with `--finish`
(`cargo xtask run shell -- --finish --show settings --seconds 9 --tap-at 3:360,375 --tap-at 6:360,375`):

| frame | GPU time | painted / composed |
|---|---|---|
| Settings at rest, wallpaper stepping | 6.0–7.5 ms | 1 / 25 |
| the page in its new colour, painted ahead alone | 10.5 ms | 1 / 8 |
| the 22 small layers (rows, labels), painted ahead | 12.7 ms | 22 / 8 |
| the frame they take their places (nothing painted) | 7.5 ms | 0 / 47 |
| the old colours fading out over the new | 10.4–10.9 ms | 0 / 48 |

From these: painting one screen of cards costs 8 ms, composing one screen 3 ms, and each painted layer 0.36 ms beside
its area. Fade frames of 10.9 ms were on time in the system shell; the 12.7 ms frame was not. The budget for painting
ahead is these numbers (`render::gl` `CAPACITY`, `COMPOSE`, `EACH`) and counts what the frame composes anyway. Late
frames per switch in the system shell: 2–3 with a budget by painted area (0.6 screen), **0 in 5 switches** now.

## The sky rests under Settings (2026-12-20, reference phone, installed shell)
The live sky stepped under the opaque Settings page (6-7 ms GPU a step). `Home::sky_seen` now counts Settings as
covering it, unless the lock screen has taken its place. Shell CPU over 20 s with Settings open and the screen on
(`/proc/<pid>/stat` utime+stime, 100 per second):

| build | ticks in 20 s | PC host, frames in 10 s at rest |
|---|---|---|
| before (I8) | 118 | 179 and 386 |
| after | 14 | 1 |

## V1 step 1: living glass (D121) (2026-12-20, reference phone, GE8320, dma-buf path)
Home with the try notice as one glass pane (600×120 px, blur 18 units, bend 10) over the moving sky. Every sky step
(20 a second) makes the pane's backdrop again (`cargo xtask run shell -- --finish --awake --seconds 12 --show try`):

| notice | GPU per sky step | frames while moving |
|---|---|---|
| plain translucent fill | 6.2–6.8 ms | p50 16.55 ms, 1 over 20 ms (the first) |
| living glass | 8.9–9.2 ms | p50 16.54 ms, 1 over 20 ms (the first) + the screenshot's |

One pane costs 2.5 ms a step while the sky moves; at rest it costs what any composed layer does. Shot:
`v1-glass-phone.png`. More panes and the simpler glass: the D129 sections below.

## D129 audit, first step: the UI was stuck at 30 fps (2026-12-20, reference phone, installed shell, composer path)
After one pause, `Presenter::present` took each frame's own signal as the next pause, for ever. Now a pause counts
only when the caller was away longer than the display's period. Also: a glass backdrop takes 2 render passes instead
of 5, nested glass reads its parent's backdrop, and only a pane's edge ring takes the full lens shader.

| same moves (pull panel down, push up) | frames over 20 ms | worst |
|---|---|---|
| before | every moving frame (33.5 ms; panel 66 ms) | 117 ms |
| after | 3 | 28.5 ms |

GPU time per frame (`xtask run shell -- --finish`, lock screen, fbdev path): 7.8–8.4 ms, 60 fps.

## D129 audit, second step: GPU time of moving frames, and the first NEON pass (2026-12-20, reference phone)
Measured per phase on the installed shell (`FrameStats.cpu_us`, slow log) and per frame with a temporary `glFinish` at
its end. A finish in mid-frame is no measure on a tiled GPU: it stores and reloads the whole target, ~2 ms each. The
processor part of a moving frame is 4–6 ms. The GPU was the problem: blended full-screen layers (wallpaper, dim) shade
every pixel, and PowerVR removes hidden pixels only between opaque layers. That is why G2.4's cutting did not pay.

| change, same 3 pulls + 3 pushes (frames with ≥ 25 layers) | GPU per frame, mean | p90 |
|---|---|---|
| before | 19.3 ms | 23.1 ms |
| glass reads its backdrop at a coordinate from the vertex stage (no dependent read) | -0.6 ms (median, lock screen) | |
| an opaque glass pane cuts the blended layers under it (≥ 32 768 px hidden) | 14.8 ms | 17.3 ms |
| + its full-width band hides what lies wholly behind it (no backdrops kept for hidden cards) | 14.4 ms | 16.4 ms |

After: 3 late frames (24–27 ms, the first of a pull) in ~300 moving frames. A dragged view now follows the finger with
no spring. Tried and dropped:
- Backdrop region = whole screen: rebuilds of 4 at 30 ms.
- All panes due in a frame in one atlas: frames making 3 backdrops 13.8 ms with it, 12.3 without. The backdrop passes
  run while the processor builds the frame, so they cost about nothing at the end; bigger targets cost more.

### D129 audit, third step: the glass shader (2026-12-20)
The quick panel open over the home's moving sky made 2 backdrops per sky step. The GE8320's driver has no GPU timer
queries, so parts were left out in turn: the panel's edge ring with the full glass shader 4.5 ms, its middle 0.8 ms,
the 5 nested panes 3.0 ms. The GPU is ALU-bound, not read-bound.

| GPU per sky-step frame | panel open | home (3 cards) |
|---|---|---|
| before | 17.3 ms | 12.4 ms |
| lens ends where its shift is under 1/8 texel; one lens read where the colour split is under half a texel; the plain read at the varying | 15.8 ms | 12.4 ms |
| straight edges in their own shader (their geometry worked out on the processor; same pixels within 1, tested) | **12.8 ms** | **10.2 ms** |

A pane's textures now have room to grow and are reused by the next pane: glass processor time in a pull's frames
2.3–3.2 → 1.0 ms. 3 pulls: 2 late frames left, was 3.

### Glass backdrops: thin things no longer streak behind frosted glass (2026-12-20)
Status bar icons showed as flickering streaks behind the quick panel, because layers thinner than a backdrop texel and
a 9-tap kernel spread by √2 both missed texels. Now each layer's quad covers every texel it touches, four reads
average a texel's footprint, and the blur is the plain 9-tap kernel (sigma 2 texels) on texels of blur/2.83 pixels.
Test: a 3 px line behind frosted glass blurs to one soft hump.

| GPU per frame (home + 3 panel pulls, end-of-frame finish) | 2 backdrops | 3 backdrops |
|---|---|---|
| before | 12.6 ms | 10.1 ms |
| 13-tap kernel, 7 × 7 reads (dropped) | 15.9 ms | 13.8 ms |
| 9-tap kernel without holes, bigger texels, footprint reads | **11.4 ms** | **8.8 ms** |

Also: a frame whose layers changed nothing is no longer drawn or shown (~0.3 s of them followed each gesture).

### A touch after a pause: the first frame no longer waits for itself on the glass (2026-12-20)
The first frame after a pause waited 13–25 ms until it was on the glass itself, so the next one often missed its
vsync. Waiting only for the next vsync brought late frames in panel pulls from 3 in 6 pulls to 2 in 6, then 0 in 12.
The X1 audit's second pass (below) changed this wait again. `clock_nanosleep` is not allowed by the shell's system
call filter (signal 31); the wait is a `poll` without descriptors.

### GPU time from fence timestamps; the simpler glass (D121, 2026-12-20)
Each frame's GPU time now comes from the kernel: the signal time of its done-fence, minus the later of when it was
sent and when the frame before it ended. Home + panel pulls ×3, mean GPU ms by backdrops made (about 1170 frames
each):

| backdrops made in the frame | 0 | 1 | 2 | 3 |
|---|---|---|---|---|
| full glass | 8.3 | 9.3 | 10.6 | 8.2 |
| simpler glass (no lens, 1.5x backdrop texels) | 8.1 | 9.5 | 10.1 | 7.7 |

The full glass fits on the GE8320 (worst frame 13.7 ms) and the switch keeps it. The `glFinish` probe read 1–2 ms
more. Where a home frame's GPU time goes (moving sky, 3 glass panes; parts left out in turn, 150 frames each, at the
GPU's one clock, 188 MHz, HARDWARE.md K4):

| frame | GPU ms |
|---|---|
| everything | 8.0 |
| sky not painted again (its cache kept) | 7.75 |
| only the sky composed (no backdrops, no panes, no text) | 4.5 |
| nothing composed (clear, write out the 720 × 1560 frame) | 2.5 |
| panel open: everything / panes not drawn / no backdrops | 9.3 / 6.2 / 5.4 |

So ~2.5 ms is the frame's own write-out, ~2 ms the sky scaled to full size, ~3.5 ms panes and text, 0.25 ms painting
the sky. With panes over it, leaving the sky out saved nothing (8.3 ms), so a display plane for it (D30's later fast
path) would not pay here.

## X1 audit: the felt lag was latency, not frame rate (2026-12-20, reference phone, installed shell, composer path)
The shell traces each gesture (`shell/src/frames.rs`, one `frames` line per run of 8+ frames in the kernel log): from
the touch sample a frame shows to the glass (the kernel time of its present fence). Script: quick-panel pulls and
pushes (`lum swipe`, 900 ms and 150 ms), Settings open and close. Before, frames were on time but each sat 13.5–15 ms
in `present`, so the picture used a finger position a whole frame older than needed: 36.5 ms touch to glass (max
45.5).

- **Late start (`screen/src/pace.rs`).** A frame starts so that its processor part ends 2 ms before the vsync it is
  sent on and its GPU part 4 ms before the vsync it is shown on, from the largest of the last 12 frames (×1.25 for the
  processor part). A late frame adds 2 ms of room, given back 5 µs a frame. The next vsync is the kernel time of the
  last frame's present fence plus a period.
- **Touch at frame time (D27, `input/src/resample.rs`).** Moves go through the resampler: the position at the frame's
  time, at most 8 ms past the newest sample (a mean over the reports since 2026-12-29, below).
- Floor on this phone: sent to glass is 16.7 ms and the GPU needs 9–11 ms before that. 28–32 ms is ~5 ms above it.

### Second pass: no late frame left in the script (2026-12-20, 37 runs after the last install)
The same script five times. "Late" here is judged by the glass: a frame shown for more than a period.

| run | runs | late | on the glass, mean / worst | touch to glass, mean (worst) | painted in the run |
|---|---|---|---|---|---|
| pull down, 900 ms | 5 | 0 | 16.8 / 17.3 | 28.9–29.9 (41.6) | 0–1 |
| push up, 900 ms | 5 | 0 | 16.8 / 17.3 | 27.8–28.9 (47.0) | 0–2 |
| pull down, 150 ms | 5 | 0 | 16.8 / 17.2 | 29.8–32.9 (41.7) | 0 |
| push up, 150 ms | 5 | 0 | 16.8 / 17.2 | 30.9–32.2 (38.2) | 0 |
| Settings scrolled | 5 | 0 | 16.8 / 17.3 | 29.7–31.0 (44.3) | 0–1 |
| Settings opened or closed by a tap | 11 | 0 | 16.8 / 17.6 | not a follow-the-finger run | 18–24 |

What changed:
- **The closed panel waits above the screen** and the renderer paints ahead what lies within a screen of the screen
  (D133), so a pull no longer paints 24 caches in its first frame. Cost: about 6 MiB (home caches 13.9 MiB on the
  phone), of which the full-screen shade was 4.3 (see tasks/X1.md; made small later, SPEED.md part 6).
- **Only frames that follow a moving finger start late** (`Ui::following`). Each gesture's first 4 frames are
  measured, not held (`Pacer::gesture`).
- **The first frame after a pause returns at once** and the second waits for it in `present`. A touch's first frame is
  sent 3.5–7 ms after it (was ~15) where the finger was at rest before.
- **"Late" is judged by the glass**, not by the time from sent to shown, which counted wrongly and added room.
- The composer's vsync times and the glass are 0.0–0.5 ms apart on this phone. The presenter corrects by the measured
  step where a phone's are not.

### Even motion: the picture's time (2026-12-28, reference phone, after "no frame late" still did not look smooth)
Every frame was on time, but showed the moment it *started*, 0 to 10 ms into its period. Now a picture is of the vsync
its frame is sent on (`screen::pace::Clock`), fingers are taken in steps as even, and a panel that reports further
apart than 8 ms is followed that much later (`input::resample`; host test at 58 Hz, no such phone measured). "Uneven":
how far a step of the picture's time is from how long the glass showed it, mean / worst, ms (injected swipes, not a
real finger):

| run | by the frame's start (before) | by the vsync (now) |
|---|---|---|
| unlock | 0.6 / 7.4 | 0.1 / 0.7 |
| panel pulled down | 0.8 / 8.9 | 0.2 / 0.5 |
| panel pushed up, Settings opened | 0.6 / 9.1 | 0.2 / 0.5 |
| into the switcher, along it, back | 0.7–1.0 / 7.5–11.6 | 0.1 / 0.4–0.6 |

Touch to glass as before (31–32 ms), 0 late. Audit (D141): a few integer operations a frame; the display's times are
only compared and clamped. Open: the shell's "late" does not see an app that draws late.

### A real finger (2026-12-28, reference phone; 20 s of real use recorded and played back through `input` on the PC)
With a real finger, which starts, turns and pauses, the picture stopped and then jumped (40 px and more).
`input::steady` held back the first reports of a start, and the resampler took the 33 to 39 ms a panel is silent at a
turn for its rate. Both are fixed, and fingers are taken 4 ms before the frame's start. Each step of the picture
against the finger's own at the best-fitting delay, all 16 phases between panel and screen:

| | behind the finger | steps wrong by over 8 px | rms |
|---|---|---|---|
| before 12-28 | 6 ms | 3.9 % | 3.34 px |
| the vsync clock alone | 7 ms | 3.7 % | 3.29 px |
| now | 7 ms | 0.8 % | 2.04 px |

On the phone, a real finger for 10 s: no picture longer than a period while something moved. The `frames` line counts
those whatever the reason; "late" leaves out frames after a pass that drew nothing. After such a pass the clock counts
from the vsync a frame is seen from (`Pacer::after_next`, `Presenter::flying`): host tests only, not yet seen with a
real finger. Two steps a period off are still there in the start-up light, cause not found. Audit (D141): nothing
else.

### A panel that reports in fits (2026-12-29, reference phone; D151)
Swiping still did not look even, because this panel reports a finger moving evenly at 350 to 1000 px/s as 1, 1, 7, 11
pixels, over and over. The filter is now a mean over the reports. Each step is judged against the finger's smoothed
path (Gauss, 16 ms), at the best-fitting delay, 8 phases, on four recordings of real use; the last was made after the
filter and its numbers were fixed:

| | 1st | 2nd | 3rd | 4th (unseen) | behind the finger |
|---|---|---|---|---|---|
| step off, rms, before | 2.95 px | 3.18 px | 3.52 px | 3.77 px | 4–6 ms |
| step off, rms, now | 1.12 px | 1.45 px | 1.56 px | 1.50 px | 15 ms |

The smoothed path favours a filter that smooths; that it looks smooth on the phone is the maintainer's word. How such
a panel is known: change of step over travel is 0.14–0.31 on the 4th recording, 0.05–0.20 for the same paths made even
at 8.3 ms, 0.00–0.03 at 4.2 ms (single gestures; summed over 100 reports or more they part at 0.13). A 60 Hz panel can
be taken for one in fits and is then followed like one. No second panel was tried. On the phone in the same use: 0
late, 13 steps a period off in some 4,300 frames, near pauses: open. Audit (D141): one filter where there were two,
over some 6 reports a frame; reports with broken times or numbers are left out, and the store is bounded.

### The mean of a path not yet known (2026-12-29, reference phone; D151)
Motion was still uneven with 785 frames in 13.2 s and 2 steps off. The mean above reached 8 ms past the frame's start,
where no report is yet, and took the finger to rest there. Replayed on the PC: four recorded strokes of that use, 6
phases, starts up to 1.5 ms early or late:

| | step off, rms | worst | over 4 px | even finger, worst | behind the finger |
|---|---|---|---|---|---|
| 14 ms before the frame, 22 either side (was) | 2.20 px | 12.7 px | 7.6 % | 3.2 px | 16 ms |
| the same, going on at the finger's speed | 2.28 px | 27.6 px | 5.2 % | 0.2 px | 14 ms |
| 22 ms and one report before, 22 either side (now) | 0.59 px | 2.9 px | 0 % | 0.2 px | 30 ms |

It also ends a stumble as a finger lets go: the last steps and the glide's first were 57, 29, 45, 43 px, now 65, 51,
43, 42. The delay follows the panel's own rate, bounded at 20 ms. A shorter mean has less delay but is less even (16
ms either side: 1.26 px). One panel only; the smoothed path it is judged by favours a filter that smooths. The length
was raised to 34 ms on 2026-12-30: "A longer mean" below.

### What the toolkit and first paints cost (`speedbench` on the phone, one A53 core)
As of 2026-12-20. Glyphs, icons, the start-up light, the home and Settings are faster since: next section.

| | ms |
|---|---|
| a frame of Settings' springs | 0.04 |
| renderer: what changed (record + damage) | 0.01 |
| read 95 glyph outlines from the font | 0.38 |

## Second speed audit: assembly and the toolkit (2026-12-27, `speedbench` on the reference phone, one A53 core)
"Before" is the build of the morning. Rust and NEON columns are the same build, both ways.

| what the phone does | before | now | gain |
|---|---|---|---|
| start-up light, the first picture | 44.6 ms | 21.3 ms | 2.1x |
| start-up light, a frame blooming / ripple far out | 6.2 / 8.4 ms | 3.0 / 4.0 ms | 2.1x |
| draw 95 glyphs at 26 px / 58 px | 1.13 / 2.00 ms | 0.88 / 1.40 ms | 1.3x / 1.4x |
| draw 95 glyphs of the living font, at rest / moved | 1.41 / 3.09 ms | 1.07 / 1.61 ms | 1.3x / 1.9x |
| app icon, 104 px | 0.82 ms | 0.57 ms | 1.4x |
| home rebuilt, nothing changed (96 layers) | 0.91 ms | 0.62 ms | 1.5x |
| Settings opens, first frame / rebuilt | 2.52 / 0.56 ms | 2.05 / 0.41 ms | 1.2x / 1.4x |

| NEON (D129) | Rust | NEON | gain |
|---|---|---|---|
| sky with halo, 4 pixels a step (was 1) | 38.8 ms | 11.7 ms | 3.3x |
| the light's rows, 4 pixels a step (was 1), blooming / far out | 8.7 / 11.8 ms | 3.0 / 4.0 ms | 2.9x / 3.0x |
| glyph coverage sum, 64x64, 16 cells a step in integers (was 4, floats) | 0.035 ms | 0.009 ms | 4.0x |
| glyph edges, 100 rings of 64 points | 0.86 ms | 0.70 ms | 1.2x |
| glyph curves, 1000 of 8 points | 0.068 ms | 0.049 ms | 1.4x |
| app icon, 104 px, 6 shapes (`lumicon`, measured before this audit) | 1.13 ms | 0.82 ms | 1.4x |

Every loop gives the reference's result to the bit on random and broken input (tests run as arm64). Edges, curves and
icons are under D129's 2x bar; edges and curves are kept because every glyph runs them. The three loops for a moved
font's deltas (`widen8`, `widen16`, `add_scaled`) have no line of their own: their gain is in "moved", most of which
comes from working out the outline once instead of twice. In use after the install: 1 late frame in 1,151 (opens,
closes, switcher; the GPU took 18.8 ms), 0 in 314 cold; start-up light 0 late of 22, its first frame 19 ms after it
starts.

## Typing (N1, 2026-12-29, reference phone)
| what the phone does | before | now |
|---|---|---|
| a key in a short text, touch to glass, mean / longest (133 frames) | – | 40 / 48 ms, 0 late |
| a key in a text of 16 KiB: toolkit / drawing | 38 ms / not taken | 14 / 18 ms |
| a row of four buttons over the keyboard is there after | over 4 s | under 0.3 s (host), before the first shot (phone) |
| the same swipes and switcher, late frames | 2 of 997 | 0 of 823 |
| a key in a note of 13 KiB (text in parts): toolkit, longest / late frames | 14 ms / every key | 8 ms / 0 of 104 |
| the edit row over that note, late frames | about 7 | 0 of 79 |

## One screen flows into the next (D156, 2026-12-30, reference phone)
Settings opened, Apps, back, closed, five times over: 20 movements, 436 to 584 frames (the second row: 16 movements
were logged). "Back" has the most on its way: eight panes, their words, a panel that leaves.

| build | late frames, all / one "back" | longest on the glass | GPU, mean of one "back" / longest |
|---|---|---|---|
| before D156 (pages faded) | 1 / 0 | 33.7 ms | 8.5 / 13 ms |
| flowing, each pane with a backdrop of its own | 30 / 9 to 10 | 49.7 ms | 16 / 38 ms |
| one backdrop for all panes on the sky | 59 / 10 | 34.1 ms | 16 / 34 ms |
| panes nobody sees through others not painted | 36 / 6 | 34.1 ms | 14 / 25 ms |
| glass shows what its box lies on, not what is beside it | 20 / 3 | 34.1 ms | 15 / 22 ms |
| a card on its way is stretched, painted at its place (now) | 2 / 0 to 1 | 33.6 ms | 14.5 / 19 ms |

Clock (eight changes of tab) and Notes (opened, a note, home): 1 late of 774. The GPU has less room than when pages
faded.

### Scrolled content between pixels (2026-12-30, reference phone)
"Late" and "uneven" say when a picture was shown and of which moment, not how far things in it moved. Scrolled content
was rounded to whole pixels: at 90 px a second (the end of every glide) that is 1, 2, 1, 2 pixels, and under 60 px a
second some frames do not move at all. It shows on the phone, not in a window or web page that shows the phone
smaller. One build, the same six swipes (four in Phone health, which scrolls; two in Settings > Apps, which fits and
springs back), with the rounding put back or not (the second run twice: 12 swipes):

| each swipe | rounded | between pixels |
|---|---|---|
| passes in which nothing had moved | 39 to 48 | 0 to 2 |
| longest between two pictures | 68 to 102 ms | 17 to 31 ms |
| late | 0 | 0 |
| GPU, mean | 12.2 to 12.6 ms | 10.9 to 12.7 ms |

Looked at, and not the cause: the backlight's flicker (some 6 kHz: the divider in the phone's device tree over the
usual 26 MHz clock, not measured) and an extra copy between GPU and panel (none: the write-back unit is not in use).

### A longer mean (2026-12-30, reference phone; D151)
Lists still stuttered under the finger, with none late in some 3,000 frames. 13 strokes, 3,323 reports of that use,
replayed on the PC (3 phases; the finger is its smoothed path, Gauss 30 ms). The panel reports such a stroke as 2, 6,
9, 1, 1, 1, 1, 1, 1, 1, 2, 6, 11 pixels, the creeping up to 130 ms long. Its driver's modes for a charger, gloves and
a cover are all off. How far a step is from the mean of its neighbours, rms, and how far the picture is behind the
smoothed path:

| mean, either side | slow (1 to 4 px a frame) | medium (4 to 12) | fast |
|---|---|---|---|
| 22 ms (was) | 0.84 px, 5 px behind | 1.28 px, 12 px | 2.67 px, 69 px |
| 34 ms (now) | 0.53 px, 8 px | 0.87 px, 17 px | 1.81 px, 93 px |
| 45 ms | 0.40 px, 12 px | 0.69 px, 23 px | 1.41 px, 113 px |
| 22 fast to 45 slow | 0.48 to 0.81 px | 0.80 to 1.08 px | 3.0 to 5.4 px |

A mean whose length follows the speed makes fast strokes worse, because its delay changes under way. One panel only.
