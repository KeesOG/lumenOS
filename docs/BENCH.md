# Benchmarks (date · commit · device · numbers). Newest last.

## G1.1 fbdev + GLES readback (2026-12-12, after 533e097, s25clone GE8320 + mtkfb; host Intel UHD 630 Mesa 26.3)
`g1demo` home scene, 720×1560, 18 instanced cards + gradient pass (2 draw calls). p50 ms, warm-up excluded.
| Device | readback mode | draw | readback | copy→fb | present | frame | fps |
|---|---|---|---|---|---|---|---|
| s25clone | sync glReadPixels | 0.30 | 20.95 | 2.61 | 9.20 | 33.06 | 30.2 |
| s25clone | PBO async (map uncached) | 0.29 | 40.93 | 2.38 | 5.98 | 49.60 | 20.2 |
| host | PBO, memory display | 0.03 | 0.80 | 0.57 | 0 | 1.78 | 290 |
Cause (D18): the GPU renders in its tiled layout; the driver detiles 4.5 MB on readback (~215 MB/s); a mapped PBO
is uncached, so reading it costs another ~20 ms. Present waits for the flip (vsync). mtkfb offers no
FBIOGET_DMABUF (EINVAL), so the GPU can't render into scanout memory through fbdev: fbdev + GPU is capped near
30 fps here. Fix at the root = zero copy (G1.2): GPU renders into dma-bufs (EGL_EXT_image_dma_buf_import and
EGL_ANDROID_image_native_buffer present) that the composer HAL / KMS scans out.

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
| Device | readback mode | draw | readback | copy→fb | present | frame | fps |
|---|---|---|---|---|---|---|---|
| s25clone native Lumen | sync glReadPixels | 0.30 | 33.10 | 2.62 | 14.27 | 50.36 | 20.0 |
Proof: g1-native.png. Slower than under Android (30.2 fps): readback 33 vs 21 ms, present 14 vs
9 ms. Cause not measured yet; the CPU sat at 900 MHz of 2001 MHz (governor `interactive`, nothing boosts it: under
Android the power HAL did). Not chased: G1.2 (zero copy) removes readback entirely, and a CPU/GPU frequency policy
is Lumen's own job (to plan). Firmware requests for absent `rgx.fw.22.87*` variants aborted in < 1 ms.

## G1.2 A: dma-buf render target on fbdev (2026-12-13, s25clone, Lumen on boot, 300 frames, p50 ms)
"wait" = glFinish (serial) or waiting for the previous frame's fence (pipelined); for readback it is glReadPixels.
| Scene | target | draw | wait | copy→fb | present | frame (p95) | fps |
|---|---|---|---|---|---|---|---|
| demo | readback | 0.30 | 33.16 | 2.63 | 14.29 | 50.36 (50.62) | 19.8 |
| demo | dma-buf, serial (glFinish) | 0.29 | 23.09 | 2.72 | 7.40 | 33.57 (33.82) | 29.7 |
| demo | dma-buf ×2, pipelined (fences) | 0.35 | 8.69 | 2.87 | 8.04 | 16.80 (33.86) | 48.5 |
| clear | readback | - | 16.81 | 2.61 | 13.96 | 33.57 (33.80) | 31.3 |
| clear | dma-buf ×2, pipelined | - | 0.79 | 3.71 | 12.11 | 16.79 (16.98) | 59.5 |
Legacy ION ion_mm_heap (id 10), pitch 2944 = fb pitch (one memcpy). CPU 900 MHz, GPU at its one listed OPP
(376 MHz, "real" 188 MHz; pinning it: 48.4 fps, no change). The demo scene is GPU fill-bound; the path holds 60.

## G1.2 B4: composer HAL, zero copy (2026-12-13, s25clone, Lumen on boot, p50 ms)
GPU renders into 3 vendor-allocator buffers (EGL native buffer), the vendor composer@2.1 scans them out as one
DEVICE layer; GPU done-fence handed to the composer, the caller paced by the previous present fence.
"present" = waiting for the previous frame on the glass + the command batch.
| Scene | frames | draw | present | copy | frame (p95) | fps | validate skipped | client-composed |
|---|---|---|---|---|---|---|---|---|
| demo | 300 | 0.41 | 16.39 | 0 | 16.83 (33.92) | 48.4 | 299/300 | 0 |
| clear | 600 | - | 16.58 | 0 | 16.79 (17.14) | 59.6 | 599/600 | 0 |
No CPU copy and no fbdev flip any more (G1.2 A spent 2.9 ms copy + 8–12 ms flip). Demo still GPU fill-bound
(G2 renderer work); the display path holds vsync. Frame: g1-2-composer.png (last presented buffer).

## G2 groundwork: where the demo's GPU time goes (2026-12-13, s25clone, GPU 188 MHz, composer path, 300 frames)
| Scene | what is drawn each frame | frame p50 (p95) | fps |
|---|---|---|---|
| demo | background shader (2 `exp` glows / pixel) + 18 SDF cards with shadows | 16.81 (34.02) | 48.5 |
| bg | background shader only | 16.81 (17.05) | 59.6 |
| cards | clear + the 18 cards | 16.80 (17.09) | 59.6 |
| cached | background drawn once into a texture, copied each frame + the 18 cards | 16.79 (17.13) | 59.4 |
Each half fits a frame alone, both together do not: the budget at 188 MHz is about two rich full-screen passes.
A texture copy instead of re-shading the background brings the same picture to vsync (1 late frame in 300:
little headroom left). Screenshot: g2-cached-bg.png. `g1demo --scene bg|cards|cached`.
| g2 (renderer, D30) | backdrop + 18 cards from cached layers, cards moved by placement | 16.80 (17.10), max 17.38 | 59.2 |
| g2 minimal | same, D23 Minimal | 16.80 (17.13), max 17.32 | 59.3 |
600 frames each, 19 layer paints in total. No frame over 17.4 ms: no dropped frame.

## G2.2: partial redraw (2026-12-13, s25clone, composer path, 600 frames, `--finish`: draw = GPU time)
| Scene | redraw | draw (GPU) p50 (p95) | screen drawn | fps |
|---|---|---|---|---|
| g2, one card floating | whole frame | 8.13 (8.27) | 100 % | 59.1 |
| g2, one card floating | buffer age + damage | 3.83 (4.33) | 25.1 % | 59.2 |

## G2.3: shadow layers (2026-12-13, s25clone, composer path, 600 frames)
| Scene | draw (GPU, `--finish`) p50 (p95) | frame max | paints | fps |
|---|---|---|---|---|
| g2, all tiles float + lift, whole frames | 10.67 (10.92) | 18.36 | 37 | 58.9 |
| g2, one card moving, partial | 4.87 (5.35) | — | 37 | 58.9 |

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
CPU: 118 glyphs (Inter, 22–120 px) laid out + rasterized in 2.53 ms (PC 0.59 ms). First frame with all 55 layer
paints: 166 ms on the phone (9 ms PC), open in tasks/G2.md.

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
| late frames (> 20 ms) per scripted run (open, close, fling) | 3 (max 34–46 ms) | 0 in 3 of 4 runs (1: clock repaint mid-fade, 33 ms) |
| same, cards drawn directly (D33, withdrawn by D34): fade frames | | 16.8–24 ms |
| G2 home compose (GPU) p50 | 10.91 ms | 10.19 ms |
| G2 16-tile repaint frame (CPU + GPU) max | 15.50 ms | 14.34 ms |
| G2 home fps (600 frames) | 59.2 | 59.4 |

## G3.3: scrolling a 500-message list (2026-12-13, s25clone, GPU 188 MHz, composer path)
`shell --script [--finish]`: open Mail, two flicks up its lazy list, close, fling a tile. 3 runs without `--finish`.

| | first try | after |
|---|---|---|
| damage per scroll frame | whole screen (viewport 62% > the 60% rule; empty rows snapped to 1 px strips) | the viewport (640x1268) |
| GPU per scroll frame (`--finish`) | 13.5 ms | 7.7–10 ms |
| lazy rebuild (CPU, new rows: view + layout + diff) | 5.7–6.4 ms | ~1 ms (text measured once, kept) |
| `Ui::frame` while gliding (CPU) | 0.25 ms | 0.25 ms |
| late frames while scrolling | every frame (33 ms) | 0 |
| late frames while the window fades in (now with ~27 row layers) | | 9 of ~20 (33 ms; GPU 16 ms); G3.4: 0 |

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
Whole shell script (`cargo xtask run shell -- --script --seconds 13`: tap Mail, two list flings, tap to close, fling a
tile), frames while moving:

| build | late frames (> 20 ms) | max |
|---|---|---|
| G3.4 (no press) | 0 | 17.4 ms |
| G3.6 press, first cut (whole window sinks; leaving group repainted each frame) | 12 | 33.8 ms |
| + leaving groups fade a snapshot, only controls sink | 1 (the open frame: 36 layers painted) | 33.6 ms |
| G3.7 paint ahead within 0.6 screen a frame (D36), 5 runs | 0 | 17.3–17.4 ms |

## A5 step 1: an app's own surface, CPU drawn (D65) (2026-12-14, s25clone, GE8320, composer path)
`cargo xtask run shell -- --play Bounce --watch --seconds 10`: open Bounce (own 638×829 surface), three taps, close.

| what | result |
|---|---|
| upload of one 638×829 frame (glTexSubImage2D) | 2.8 ms CPU in the call + 1.7 ms GPU = 4.5 ms |
| frames presented by the app in ~8 s | 475 (one per screen frame) |
| late frames (> 20 ms), 3 runs | 0 (max 17.2 ms) |
| before the toolkit fixes (settled spring off its target; leaving group hid nothing) | 1–11 late, max 33.9 ms |

## A5 step 1b: zero-copy CPU surface (D66) (2026-12-14, s25clone, GE8320, legacy ION heap 10)
Same build and scene as above, `--finish` (glFinish after each frame), per screen frame while Bounce runs.

| path | CPU in `frame()` | GPU (glFinish) | total |
|---|---|---|---|
| copy (sealed memfd + glTexSubImage2D, D65) | 4.9 ms | 4.5 ms | 9.4 ms |
| zero-copy (dma-buf imported as a texture, D66) | 0.35 ms | 4.9 ms | 5.2 ms |

3 runs `--play Bounce --watch --seconds 10`: 475/475/464 frames presented, 0 late frames (max 17.2 ms).

## L1: live home sky (D74) (2026-12-16, s25clone, GE8320 at 188 MHz, composer path)
`shell --seconds 12 --awake --finish` on the home screen while the sky moves; one step = the sky repainted and the
screen recomposed (59 layers).

| sky paint | GPU per step (glFinish) | frames |
|---|---|---|
| full resolution, every frame | 32.7 ms | 20 fps: every frame late |
| 4 px per texel (a sixteenth), 20 steps a second | 9.0 ms | 0 late, 20 steps a second, idle between |

Whole shell script (`--script --seconds 13`), the sky stepping only after the UI was still for two frames
(otherwise a step on top of a window opening cost 5 late frames a run): 8 runs alternating with the sky off: sky on
0 late in 8, sky off 1 late in 8. Over all 40 runs with this rule a single late frame shows now and then with or
without the sky (sky on 3/24, off 1/16), never within 450 ms of a sky step: not the sky's. Open (watch).
Still home, untouched: 510 frames in 40 s (the sky's 20 s after start plus its ease-out), then none.

## D43 / audit P1: scene bookkeeping per frame (2026-12-16, `scenebench`, no GPU; s25clone MT6765 + host i7)
`History::clip` (= `Scene::record` + `damage`) per frame, p50 / p99 µs. Scene: background, clipped list rows,
groups of 10 (10%), one moving card. `1 card` = one layer moves; `scroll` = every row moves 3 px.
Run: `cargo run --release -p scenebench` (host), `cargo xtask run scenebench` (phone).

| layers | frame | phone before | phone after | host before | host after |
|---|---|---|---|---|---|
| 100 | 1 card | 216 / 286 | 48 / 100 | 19 / 50 | 5 / 14 |
| 100 | scroll | 79 / 115 | 62 / 104 | 18 / 48 | 6 / 22 |
| 1000 | 1 card | 8184 / 8363 | 347 / 636 | 1258 / 1385 | 54 / 116 |
| 1000 | scroll | 6405 / 6594 | 419 / 813 | 1255 / 1442 | 58 / 125 |
| 5000 | 1 card | 233244 / 234452 | 4322 / 6283 | 33028 / 34140 | 258 / 444 |
| 5000 | scroll | 236320 / 237837 | 5982 / 7598 | 41005 / 42756 | 284 / 468 |

Before: every lookup scanned the layers (O(n²) a frame): half the frame budget at 1000 layers on the phone. After:
id → position index, group members listed once per scene change, `damage` indexed by id: linear.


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

From these: a screen of cards painted costs 8 ms, a screen composed 3 ms, each painted layer 0.36 ms beside its
area; fade frames of 10.9 ms were on time in the system shell, the 12.7 ms frame was not. The budget for painting
ahead is now those numbers (`render::gl` `CAPACITY`, `COMPOSE`, `EACH`), counting what the frame composes anyway.

Late frames (> 20 ms) per switch in the system shell, from its log:

| build | late frames per switch |
|---|---|
| each changed layer painted twice in the frame of the change | 2 (50 ms, 33 ms: 49 painted) |
| new colours painted ahead, budget by painted area (0.6 screen) | 2–3 (33–34 ms) |
| budget by what the frame can do | 0 (5 switches) |

## The sky rests under Settings (2026-12-20, reference phone, installed shell)
The live sky stepped under the opaque Settings page (1 painted, 25 composed, 6-7 ms GPU a step: K1 step 2,
"seen"). `Home::sky_seen` now counts Settings (unless the lock screen has taken its place) as covering it.
Shell CPU over 20 s with Settings open and the screen on (`/proc/<pid>/stat` utime+stime, 100 per second):

| build | ticks in 20 s | PC host, frames in 10 s at rest |
|---|---|---|
| before (I8) | 118 | 179 and 386 |
| after | 14 | 1 |

## V1 step 1: living glass (D121) (2026-12-20, reference phone, GE8320, dma-buf path)
Home with the try notice as one glass pane (600×120 px, blur 18 units, bend 10) over the moving sky: every sky step
(20 a second) changes what lies behind the pane, so its backdrop is made again each step (the layers under it
composed at 1/4 size, then two blur passes). GPU time per sky step with `--finish`
(`cargo xtask run shell -- --finish --awake --seconds 12 --show try`), same scene, the pane as glass or as a fill:

| notice | GPU per sky step | frames while moving |
|---|---|---|
| plain translucent fill | 6.2–6.8 ms | p50 16.55 ms, 1 over 20 ms (the first) |
| living glass | 8.9–9.2 ms | p50 16.54 ms, 1 over 20 ms (the first) + the screenshot's |

One pane costs 2.5 ms a step while the sky moves; when the sky rests the backdrop is kept and the pane costs what
any composed layer does. Proof: `v1-glass-phone.png`, the frosted notice with its lit rim, taken in the
shell on the phone (cropped below the status bar). Open: more panes at once and the cheaper tier chosen by measured
GPU time (V1 step 1).


## D129 audit, first step: the UI was stuck at 30 fps (2026-12-20, reference phone, installed shell, composer path)
Moving frames (quick panel pulled and pushed, home) took 33.5 ms each, panel moves 66 ms; CPU 1–4 ms a frame at
2001 MHz (the top: the processor was not capped). Cause: after one pause, `Presenter::present` waited for each new
frame to reach the glass (two periods here) and then took that frame's own signal as the next pause, for ever.
Now a pause counts only when the caller was away longer than the display's period (from the composer).
Also: a glass backdrop is made in 2 render passes instead of 5 (one 5×5 blur), nested glass reads its parent's
backdrop, and a pane's middle takes a cheap shader (only its edge ring the full lens).

| same moves (pull panel down, push up) | frames over 20 ms | worst |
|---|---|---|
| before | every moving frame (33.5 ms; panel 66 ms) | 117 ms |
| after | 3 | 28.5 ms |
GPU time per frame (`xtask run shell -- --finish`, lock screen, fbdev path): 7.8–8.4 ms, 60 fps.

## D129 audit, second step: GPU time of moving frames, and the first NEON pass (2026-12-20, reference phone)
Measured per phase on the installed shell (`FrameStats.cpu_us`, slow log) and per frame with a temporary end-of-frame
`glFinish` (a finish mid-frame is no measure on a tiled GPU: it stores and reloads the whole target, ~2 ms each).
The processor part of a moving frame is 4–6 ms; the GPU part was the problem: panel moves needed **19.3 ms** of GPU
a frame (p90 23.1) at the GPU's 188 MHz (HARDWARE.md, K4), over the 16.7 ms a frame has.
Cause: the wallpaper and the full-screen dim under the quick panel are drawn blended, so the GPU shades every pixel
of them, and the panel shades its own again. PowerVR removes hidden pixels only between opaque layers (why G2.4's
cutting did not pay); a blended layer in between ends that.

| change, same 3 pulls + 3 pushes (frames with ≥ 25 layers) | GPU per frame, mean | p90 |
|---|---|---|
| before | 19.3 ms | 23.1 ms |
| glass reads its backdrop at a coordinate from the vertex stage (no dependent read) | -0.6 ms (median 12.6 → 12.0, lock screen) | |
| an opaque glass pane cuts the blended layers under it (≥ 32 768 px hidden) | 14.8 ms (two runs: 14.8, 14.8) | 17.3 ms |
| + its full-width band hides what lies wholly behind it (no backdrops kept for hidden cards) | 14.4 ms | 16.4 ms |
| tried, dropped: backdrop region = whole screen (a slid pane keeps it) | median 13.7 but rebuilds of 4 at 30 ms | 30.3 ms |
After: 3 late frames (24–27 ms, the first of a pull) in ~300 moving frames. A dragged view (the panel under the
finger) now follows the finger with no spring (toolkit rule), so it no longer trails behind.

| NEON (D129) | Rust | NEON | gain |
|---|---|---|---|
| glyph coverage sum, 64×64 (`speedbench`) | 0.056 ms | 0.024 ms | 2.3x |
Drawing 95 glyphs at 58 px: 2.81 → 2.00 ms.

Tried, dropped: all panes due in a frame in one atlas, made in 2 passes in total instead of 2 per pane. Same
home + pulls, GPU left after the processor's part (end-of-frame finish): frames making 3 backdrops 12.3 ms without
it, 13.8 ms with it; frames making none 12.5 ms. The backdrop passes run while the processor builds the frame's
compose, so they cost about nothing at the end; the atlas's bigger targets cost more (load and store of the tiles).
Earlier per-backdrop numbers (2.3 ms) came from finishes in mid-frame and overstated them.

### D129 audit, third step: the glass shader (2026-12-20)
The quick panel open over the home's moving sky made 2 backdrops per sky step at 17.3 ms of GPU, over the 16.7 ms
frame (a slider drag at the same time drops every third frame). No GPU timer queries on the GE8320's driver, so
measured by leaving parts out (end-of-frame finish, same scene): the panel's edge ring with the full glass shader
4.5 ms, its middle 0.8 ms, the 5 nested panes 3.0 ms. The GPU is ALU-bound, not read-bound.

| GPU per sky-step frame | panel open | home (3 cards) |
|---|---|---|
| before | 17.3 ms | 12.4 ms |
| lens ends where its shift is under 1/8 texel (eased, no seam); one lens read where the colour split is under half a texel; the plain read at the varying (fetched ahead) | 15.8 ms | 12.4 ms |
| straight edges in their own shader (straight-line distance, normal and light facing worked out on the processor; the same pixels within 1, tested) | **12.8 ms** | **10.2 ms** |

Also: a pane's textures have room to grow (a pulled panel no longer makes new ones each frame: glass processor
time in those frames 2.3–3.2 → 1.0 ms), and the textures of a pane that went serve the next one. 3 pulls: 2 late
frames left (present waits 24–27 ms at a pull's end), was 3.

### Glass backdrops: thin things no longer streak behind frosted glass (2026-12-20)
Behind the quick panel (blur 32, backdrop at 1/8) the status bar's icons showed as streaks and blocks, flickering as
they moved. Two causes: a layer thinner than a backdrop texel got a quad that covered no texel's middle (not drawn,
or drawn whole where it did), and the blur's 9-tap kernel spread by √2 read past whole texels (one bright thing
came out as separate copies). Now each layer's quad covers every backdrop texel it touches, four reads average a
texel's footprint, and the blur is the plain 9-tap kernel (no holes, sigma 2 texels) on texels of blur/2.83
pixels (down 8 → 11 for the panel, 3 → 4 for the home cards), so it blurs as far as before. Test: a 3 px line
behind frosted glass blurs to one soft hump (fails with either old part). A 13-tap kernel in 7 × 7 reads instead
cost 3 ms more a frame and was dropped.

| GPU per frame (home + 3 panel pulls, end-of-frame finish) | 2 backdrops | 3 backdrops |
|---|---|---|
| before | 12.6 ms | 10.1 ms |
| 13-tap kernel, 7 × 7 reads (dropped) | 15.9 ms | 13.8 ms |
| 9-tap kernel without holes, bigger texels, footprint reads | **11.4 ms** | **8.8 ms** |

Also: a frame whose layers changed nothing is no longer drawn or shown (the shell waits for the next vsync
instead); after each gesture ~0.3 s of such frames were composed and presented.

### A touch after a pause: the first frame no longer waits for itself on the glass (2026-12-20)
The first frame after a pause waited until it was itself on the glass, 1.5–2 periods after it was sent (13–25 ms
measured in the presenter), so the frame after it started late and, needing processor 3.4 + GPU ~13 ms, often
missed its vsync. Now the presenter waits only for the next vsync (the composer's last vsync time and the period),
the next frame starts on it and waits for the first on the glass as every frame does; its GPU work starts a period
earlier. Late frames (over 20 ms) in panel pulls, open + close, same script:

| | pulls | late frames in the pulls |
|---|---|---|
| waits for itself on the glass | 6 | 3 |
| waits for the next vsync | 6 + 12 | 2 + **0** |

A first build slept with `clock_nanosleep`: the shell's system call filter ended it (signal 31); the wait is a
`poll` without descriptors, rounded up to the millisecond.

### GPU time from fence timestamps; the simpler glass (D121, 2026-12-20)
Each frame's GPU time now comes from the kernel: the signal time of its done-fence, minus the later of when it was
sent and when the frame before it ended. Home + panel pulls (open, close) ×3, mean GPU ms by backdrops made in the
frame (about 1170 frames each):

| backdrops made in the frame | 0 | 1 | 2 | 3 |
|---|---|---|---|---|
| full glass | 8.3 | 9.3 | 10.6 | 8.2 |
| simpler glass (no lens, 1.5x backdrop texels) | 8.1 | 9.5 | 10.1 | 7.7 |

Frames that make no backdrop cost as much as those that do: composing the screen at full size is the GPU's work
here, not the glass. The full glass fits on the GE8320 (worst frame 13.7 ms) and the switch keeps it. The
end-of-frame finish probe read 1–2 ms more (it also counts the driver's own flush).

Where a home frame's GPU time goes (moving sky, 3 glass panes; parts left out in turn, 150 frames each, GE8320 at
its one clock, 188 MHz, HARDWARE.md K4):

| frame | GPU ms |
|---|---|
| everything | 8.0 |
| sky not painted again (its cache kept) | 7.75 |
| only the sky composed (no backdrops, no panes, no text) | 4.5 |
| nothing composed (clear, write out the 720 × 1560 frame) | 2.5 |
| panel open: everything / panes not drawn / no backdrops | 9.3 / 6.2 / 5.4 |

So ~2.5 ms is the frame's own write-out, ~2 ms the sky scaled up to full size, ~3.5 ms panes and text, 0.25 ms the
sky's painting; making backdrops costs almost nothing. With panes over the sky, leaving the sky out saved nothing
(8.3 ms): handing the sky to a display plane (D30's later fast path) would not pay here.


## X1 audit: the felt lag was latency, not frame rate (2026-12-20, reference phone, installed shell, composer path)
A per-gesture trace in the shell (`shell/src/frames.rs`, one `frames` line a run of 8+ frames in the kernel log)
times each frame from the touch sample it shows to the glass (the kernel time of its present fence). Script:
quick-panel pulls and pushes (`lum swipe`, 900 ms and 150 ms), Settings open and close. Before: frames were on
time (gap 16.8 ms, 0–1 late a run), but each finished frame then sat 13.5–15 ms in `present` waiting for the frame
before it to reach the glass: the picture was built from a finger position a whole frame older than needed.

| run (ms, mean / max) | held before start | wait in present | touch to glass | late |
|---|---|---|---|---|
| before: pull down, 67 frames | 0 | 14.0 | 36.5 / 45.5 | 0–1 |
| late start + resampled touch: pull down, 55 frames | 5.0 / 10.9 | 8.2 | 31.9 / 36.8 | 0 |
| same: push up, 76 frames | 8.9 | 5.6 | 28.8 / 33.9 | 0 |
| same: fast pull (150 ms), 12 frames | | | 33.5 | 0 |
| same: Settings opens, 29 frames | | | 30.4 (before 26–29 from the tap) | 1 (32.0 ms gap) |

- **Late start (`screen/src/pace.rs`).** A frame starts so that its processor part ends 2 ms before the vsync it is
  sent on and its GPU part 4 ms before the vsync it is shown on, from the largest of the last 12 frames (×1.25
  for the processor part); a late frame adds 2 ms of room, given back 5 µs a frame. The next vsync is the kernel
  time of the last frame's present fence plus a period. (Written here first: "the composer's vsync times are
  not in phase with the glass on this phone". Measured in the second pass below: they are, within 0.5 ms.)
- **Touch at frame time (D27, `input/src/resample.rs`).** The shell had the resampler but gave the toolkit raw
  samples. Moves now go through it: the position at the frame's time, at most 8 ms past the newest sample.
- Floor on this phone: a frame sent at a vsync is on the glass a period later (sent to glass 16.7 ms), the GPU
  needs 9–11 ms of the period before that. 28–32 ms is ~5 ms above that floor; the margins are the rest.

### Second pass: no late frame left in the script (2026-12-20, 37 runs after the last install)
The same script, five times: slow and fast pulls and pushes of the quick panel, Settings opened by a tap,
scrolled and closed. The trace now also says how long the glass showed each frame (present fence to present
fence): that is what "late" means, a frame shown for more than a period.

| run | runs | late | on the glass, mean / worst | touch to glass, mean (worst) | painted in the run |
|---|---|---|---|---|---|
| pull down, 900 ms | 5 | 0 | 16.8 / 17.3 | 28.9–29.9 (41.6) | 0–1 |
| push up, 900 ms | 5 | 0 | 16.8 / 17.3 | 27.8–28.9 (47.0) | 0–2 |
| pull down, 150 ms | 5 | 0 | 16.8 / 17.2 | 29.8–32.9 (41.7) | 0 |
| push up, 150 ms | 5 | 0 | 16.8 / 17.2 | 30.9–32.2 (38.2) | 0 |
| Settings scrolled | 5 | 0 | 16.8 / 17.3 | 29.7–31.0 (44.3) | 0–1 |
| Settings opened or closed by a tap | 11 | 0 | 16.8 / 17.6 | not a follow-the-finger run | 18–24 |

What was late before, and why:
- **The first frame of every pull painted the panel's 24 caches** (draw 10.7 ms, gap 32.5 ms). The closed panel
  now waits above the screen and the renderer paints ahead what lies within a screen of the screen (D133):
  a pull paints 0–1 layers. Cost: home caches 13.9 MiB on the phone with the panel ready; in the host window
  (the phone's size) 8.0 MiB without the panel in the tree, 14.1 with it open: about 6 MiB, of which the
  full-screen shade is 4.3 (a flat colour kept at full size: open, see tasks/X1.md).
- **The frame that opens Settings was held 12 ms for a frame expected to take 2 and taking 7.** Only frames that
  follow a moving finger start late now (`Ui::following`); a press, a tap and motion nobody holds start at once.
  Each gesture's first 4 frames are measured, not held (`Pacer::gesture`): a panel pull costs the GPU 11 ms
  where the home at rest cost 5.
- **After a pause the presenter waited for the next vsync before returning.** The second frame of every gesture
  was then handed to the GPU 5–6 ms into its period; with 11 ms of GPU work it missed its vsync (3 of 6 pulls).
  The first frame now returns at once and the second waits in `present` for it, as every frame of a stream
  does: handed over at the start of a period. A touch's first frame is sent 3.5–7 ms after it where the
  finger was at rest before (was ~15).
- **"Late" was judged by how long a frame took from sent to shown.** Two frames sent within one period made the
  third look late, and each such case moved every later frame's start 2 ms earlier (the room reached 9 ms and
  the latency gain was gone). Judged now by the glass: shown more than a period after the frame before it.
- The composer's vsync times and the glass are in step on this phone: 0.0–0.5 ms apart in every run (measured
  from each present fence; the shell's `frames` line prints it). The presenter corrects by the measured step
  where a phone's are not.

### Even motion: the picture's time (2026-12-28, reference phone, after "no frame late" still did not look smooth)
Every frame was on time, but what it showed was worked out for the moment it *started*: 0 to 10 ms into its period, as the
pacer held it or not. Springs, scrolls and the finger so moved in uneven steps. Now a picture is of the vsync its frame is
sent on (`screen::pace::Clock`), fingers are taken in steps as even, between two reports where the time asks it, and a panel
that reports further apart than 8 ms is followed that much later (`input::resample`; host test at 58 Hz, no such phone
measured). "Uneven": how far a step of the picture's time is from how long the glass showed it, mean / worst, ms; both clocks
in the same runs (injected swipes, not a real finger; the `frames` line now says it).

| run | by the frame's start (before) | by the vsync (now) |
|---|---|---|
| unlock | 0.6 / 7.4 | 0.1 / 0.7 |
| panel pulled down | 0.8 / 8.9 | 0.2 / 0.5 |
| panel pushed up, Settings opened | 0.6 / 9.1 | 0.2 / 0.5 |
| into the switcher, along it, back | 0.7–1.0 / 7.5–11.6 | 0.1 / 0.4–0.6 |

Touch to glass as before (31–32 ms), 0 late. Audit (D141): speed: a few integer operations a frame. Flow: one clock for motion
and fingers; a pass that draws nothing is no step (the first version counted them and ran ahead). Security: the display's
times are only compared and clamped. Better ways: the shell's "late" does not see an app that draws late: open.

### A real finger (2026-12-28, reference phone; 20 s of real use recorded and played back through `input` on the PC)
The injected swipes above move evenly; a finger starts, turns and pauses, and there the picture stopped and then jumped (up to
40 px and more). Two causes: `input::steady` took the first reports of a start for a catch-up of the panel's and held them back
(now only what the panel did before the newest two reports counts, and a finger that got 13 units in three reports has
started); and the resampler, since the change above, took the 33 to 39 ms a panel is silent at a turn for its rate. Fingers
are also taken 4 ms before the frame's start: more often between two reports than past the newest.
Each step of the picture against the finger's own at the best-fitting delay, all 16 phases between panel and screen:

| | behind the finger | steps wrong by over 8 px | rms |
|---|---|---|---|
| before 12-28 | 6 ms | 3.9 % | 3.34 px |
| the vsync clock alone | 7 ms | 3.7 % | 3.29 px |
| now | 7 ms | 0.8 % | 2.04 px |

On the phone after it, a real finger for 10 s: no picture longer than a period while something moved. The `frames` line now
counts those whatever the reason; "late" leaves out frames after a pass that drew nothing. Audit (D141): speed: one more line
through at most 32 samples a report. Flow, security: nothing. Better ways: single steps a
period off, seen in that same use (17 ms, with no picture shown too long): after a pass that drew nothing a frame is seen a
period sooner after its start than in a stream, and the clock counted from the sending. It now counts from the vsync a frame
is seen from (`Pacer::after_next`, `Presenter::flying`), and the `frames` line counts steps off. Host tests only: not yet
seen with a real finger; two such steps are still there in the start-up light, cause not found.

### A panel that reports in fits (2026-12-29, reference phone; D151)
After the two fixes above every frame was on time and of the right moment (10 s and more of a real finger: worst step 0.5 ms
off), and swiping still did not look even. The table above took the panel's reports for the finger, and they are not: at 350 to
1000 px/s it reports a finger moving evenly as 1, 1, 7, 11 pixels, over and over, and the screen showed 12, 7, 16, 8 a frame.
Now each step is judged against the finger's smoothed path (Gauss, 16 ms), at the best-fitting delay, 8 phases between panel
and screen, four recordings of real use; the last was made after the filter and its numbers were fixed:

| | 1st | 2nd | 3rd | 4th (unseen) | behind the finger |
|---|---|---|---|---|---|
| step off, rms, before | 2.95 px | 3.18 px | 3.52 px | 3.77 px | 4–6 ms |
| step off, rms, now | 1.12 px | 1.45 px | 1.56 px | 1.50 px | 15 ms |

The smoothed path favours a filter that smooths; that it looks smooth on the phone is the maintainer's word. How a panel is
known: change of step over travel 0.14–0.31 on the 4th recording, 0.05–0.20 for the same paths made even at 8.3 ms, 0.00–0.03
at 4.2 ms (single gestures; summed over 100 reports or more they part at 0.13). A panel at 60 Hz can be taken for one in fits: it is
then followed like one. No second panel was tried. On the phone in the same use: 0 late, 13 steps a period off in some 4,300
frames, near pauses: open. Audit (D141): speed: a mean over some 6 reports a frame, less than the line fits it replaces.
Flow: one filter where there were two; a lift no longer moves what was shown. Security: reports with broken times or numbers
are left out, the store is bounded. Better ways: those 13 steps.

### The mean of a path not yet known (2026-12-29, reference phone; D151)
The maintainer still saw uneven motion; the display's own times said 785 frames in 13.2 s, 2 steps off. The mean above reached
8 ms past the frame's start, where no report is yet, and took the finger to rest there: for a part that changes with the
age of the newest report. Replayed on the PC: four recorded strokes of that use, 6 phases, starts up to 1.5 ms early or late:

| | step off, rms | worst | over 4 px | even finger, worst | behind the finger |
|---|---|---|---|---|---|
| 14 ms before the frame, 22 either side (was) | 2.20 px | 12.7 px | 7.6 % | 3.2 px | 16 ms |
| the same, going on at the finger's speed | 2.28 px | 27.6 px | 5.2 % | 0.2 px | 14 ms |
| 22 ms and one report before, 22 either side (now) | 0.59 px | 2.9 px | 0 % | 0.2 px | 30 ms |

It also ends a stumble as a finger lets go (such a panel reports a lifting finger as nearly still): the last steps and the
glide's first were 57, 29, 45, 43 px, now 65, 51, 43, 42. The delay follows the panel's own rate. Audit (D141): speed: the
same mean; flow: no new path; security: the rate is bounded (20 ms); better ways: less delay with a shorter mean is less
even (16 ms either side: 1.26 px). One panel only; the smoothed path it is judged by favours a filter that smooths.

### NEON, fourth pass: app icons (D129, `lumicon`, `speedbench` on the phone)
| | Rust | NEON | gain |
|---|---|---|---|
| app icon, 104 px, 6 shapes (once per icon at the shell's start) | 1.13 ms | 0.82 ms | 1.4x |
Two loops in NEON, four pixels a step (a shape laid over the picture by its coverage; the picture to bytes), and
each shape laid over its own rows only. The reference's bytes on random icons, sizes that are not whole groups
of 4, and broken numbers (tests run as arm64). The rest of an icon's time is the edge accumulation of seven
rasters, which is scalar work.

### NEON, second and third pass: the start-up light and the sky (D129, `glow`, `speedbench` on the phone)
| | Rust | NEON | gain |
|---|---|---|---|
| start-up light, one frame, blooming | 8.17 ms | 6.37 ms | 1.3x |
| start-up light, one frame, ripple far out | 10.99 ms | 8.53 ms | 1.3x |
| sky with halo, the whole picture (once a start) | 38.6 ms | 31.5 ms | 1.2x |
(Superseded 2026-12-27: four pixels a step, 3x; see the second speed audit below.)
Byte for byte the reference's picture (tests run as arm64 under QEMU in `cargo xtask check`). Under D129's 2x
bar: each pixel reads five table entries one at a time, which NEON on an A53 cannot gather faster. Kept because
both run in the first process's start-up frames; a 2x there needs the tables gone (a closed form), not assembly.

### What the toolkit and first paints cost (`speedbench` on the phone, one A53 core)
| | ms |
|---|---|
| home rebuilt, nothing changed (view + layout + diff, 73 layers) | 0.49 |
| Settings opens, first frame (96 layers) | 1.32 |
| Settings rebuilt, nothing changed | 0.20 |
| a frame of its springs | 0.04 |
| renderer: what changed (record + damage) | 0.01 |
| read 95 glyph outlines from the font | 0.38 |
| draw 95 glyphs at 26 px / 58 px | 1.13 / 2.01 |
| variable font (D127), 95 glyphs at 36 px: at rest / moved along weight and size | 1.41 / 3.06 |
| draw an app icon, 104 px, 6 shapes | 1.13 (0.82 in NEON, above) |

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

Every loop gives the reference's result to the bit on random and broken input (tests run as arm64). The edges and
curves are under D129's 2x bar and kept because every glyph runs them. The three loops for a moved font's deltas
(`widen8`, `widen16`, `add_scaled`) have no line of their own; their gain is in "moved", with the outline worked out
once instead of twice, which is the larger part.
In use after the install: 1 late frame in 1,151 (opens, closes, switcher; the GPU took 18.8 ms), 0 in 314 cold;
start-up light 0 late of 22, its first frame 19 ms after it starts.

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
Settings opened, Apps, back, closed, five times over: 20 movements, 436 to 584 frames
(the second row: 16 movements were logged). "Back" is the step with most on its way: eight panes, their words, a panel that leaves.
| build | late frames, all / one "back" | longest on the glass | GPU, mean of one "back" / longest |
|---|---|---|---|
| before D156 (pages faded) | 1 / 0 | 33.7 ms | 8.5 / 13 ms |
| flowing, each pane with a backdrop of its own | 30 / 9 to 10 | 49.7 ms | 16 / 38 ms |
| one backdrop for all panes on the sky | 59 / 10 | 34.1 ms | 16 / 34 ms |
| panes nobody sees through others not painted | 36 / 6 | 34.1 ms | 14 / 25 ms |
| glass shows what its box lies on, not what is beside it | 20 / 3 | 34.1 ms | 15 / 22 ms |
| a card on its way is stretched, painted at its place | 2 / 0 to 1 | 33.6 ms | 14.5 / 19 ms |

Clock (eight changes of tab) and Notes (opened, a note, home): 1 late of 774. The GPU has less room than when pages faded.

### Scrolled content between pixels (2026-12-30, reference phone)
"Late frames" and "uneven" say when a picture was shown and of which moment, not how far things in it moved. Content that
scrolls was rounded to whole pixels: up to half a pixel off in every frame, which at 90 px a second (the end of every glide)
is 1, 2, 1, 2 pixels, and slower than 60 px a second frames with no movement between those with one. In a window or a web
page that shows the phone smaller this is under a pixel of the screen and not seen; on the phone it is.
One build, the same six swipes (four in Phone health, which scrolls; two in Settings > Apps, which fits and springs back), only
the rounding put back or not (the second run twice: 12 swipes):
| each swipe | rounded | between pixels |
|---|---|---|
| passes in which nothing had moved | 39 to 48 | 0 to 2 |
| longest between two pictures | 68 to 102 ms | 17 to 31 ms |
| late | 0 | 0 |
| GPU, mean | 12.2 to 12.6 ms | 10.9 to 12.7 ms |

Also looked at, and not the cause: the backlight's flicker (some 6 kHz: the divider in the phone's device tree over the usual
26 MHz clock, not measured) and an extra copy between the GPU and the panel (none: the write-back unit is not in use).

### A longer mean (2026-12-30, reference phone; D151)
The maintainer still saw lists stutter under the finger, with none late in some 3,000 frames. 13 strokes, 3,323 reports of that
use, replayed on the PC (3 phases; the finger is its smoothed path, Gauss 30 ms). Such a stroke is reported as 2, 6, 9, 1, 1, 1,
1, 1, 1, 1, 2, 6, 11 pixels, the creeping up to 130 ms long. The panel's driver has modes for a charger, gloves and a cover:
all off. How far a step is from the mean of its neighbours, rms, and how far the picture is behind the smoothed path:
| mean, either side | slow (1 to 4 px a frame) | medium (4 to 12) | fast |
|---|---|---|---|
| 22 ms (was) | 0.84 px, 5 px behind | 1.28 px, 12 px | 2.67 px, 69 px |
| 34 ms (now) | 0.53 px, 8 px | 0.87 px, 17 px | 1.81 px, 93 px |
| 45 ms | 0.40 px, 12 px | 0.69 px, 23 px | 1.41 px, 113 px |
| 22 fast to 45 slow | 0.48 to 0.81 px | 0.80 to 1.08 px | 3.0 to 5.4 px |

A mean whose length follows the speed makes fast strokes worse: its delay changes under way. One panel only.
