# Decisions

The numbered log of design decisions, newest last. Code and docs cite them as D1, D2, …. A decision is never edited
away; a later one amends or replaces it and says so. The design as one story: [DESIGN.md](DESIGN.md).

**D1 · 2026-12-12 · Apps are native code, as fast as possible, and easy for AI to write.** No WebAssembly, VM or
interpreter. AI-friendly through a small, consistent, documented system API, the host simulator and screenshot tests,
not through a high-level language.

**D2 · 2026-12-12 · Only low-level languages and assembly.** No JS/TS, Java/Kotlin, Python or managed runtimes in the OS
or app SDK. The system API is a plain C ABI, usable from any low-level language. (Which languages: D5.)

**D3 · 2026-12-12 · New code; Pulsar contributes knowledge only.** Reused: device facts, docs, lessons, the stock backup
(`../Pulsar/.private/backup/stock-2026-11-13`). No code is copied. Restated 2026-12-13, after G1.2 B had ported binder,
hwsm/sm, composer client + mapper and vendorrc: those are being rewritten from scratch in Lumen's own design, binder
first; Pulsar is read for facts (codes, layouts, causes) only.

**D4 · 2026-12-12 · Boot-image install on the reference phone first; every other phone stays in the design.** First
boot: our kernel-side image on `boot` of the s25clone (way back: fastboot + stock backup). The HAL traits are designed
from day one for the GSI/Treble path (any unlocked phone) and the mainline path (new OEM devices).

**D5 · 2026-12-12 · The OS and the first app SDK are Rust, with assembly for hot paths.** The C ABI lets C, Zig and asm
apps work too. A hot path gets asm only when a measurement shows a significant gain over Rust.

**D6 · 2026-12-12 · Look: a new identity built on depth and motion.** Glassy layers, blur, physics springs, gesture
navigation, dark by default, 60 fps on the cheapest supported phone.

**D7 · 2026-12-12 · No Android apps, ever.** No APK support, no Android runtime, no container.

**D8 · 2026-12-12 · Name: Lumen.**

**D9 · 2026-12-12 · Apps get both UI paths.** Default: the app sends a UI tree; the system compositor draws and animates
it (shared look, no stutter, low memory). Escape hatch: the app renders its own GPU surface (games, custom renderers),
composited like any other layer.

**D10 · 2026-12-12 · Every app is its own sandboxed process.** Linux namespaces + seccomp (works on 4.9 vendor kernels;
Landlock when the kernel has it), permissions granted at runtime.

**D11 · 2026-12-12 · One signed app file.** Binary + manifest + assets, installed from a store app or a file;
one-command sideload for developers. Format: D13.

**D12 · 2026-12-12 · Milestone order.** First the simulator window and the phone over adb (no flash), then boot from
`boot` as the real OS. (Order replaced by D20.)

**D13 · 2026-12-12 · App file format `.lum`.** Header + manifest + native binaries per architecture (aarch64 for phones,
x86_64 for the simulator, riscv64 later) + page-aligned assets, memory-mapped straight from the file (no unpacking).
Ed25519 signature (now hybrid, D50 (4)) over a hash tree, checked per page as read; updates download only changed
chunks.

**D14 · 2026-12-12 · The system is written from the ground up; complex apps may use open source.** System =
kernel-facing code, init, HAL backends, renderer, compositor, UI toolkit, text, image decoders, app runtime, services,
installer, updater. Development-only tools that never ship (xtask, tests, simulator window glue) may use crates.
Cryptography: D16. Restated 2026-12-13: the only foreign code that runs is the essential vendor driver a block needs
(GPU EGL/GLES blobs) plus what it loads itself (bionic linker/libc, VNDK libs). Android tools and services
(linkerconfig, property service, ueventd, logd, servicemanagers, init) never run; Lumen writes what the drivers expect
from them.

**D15 · 2026-12-12 · Everything works on all phones.**
- One system image for every arm64 phone, built for baseline ARMv8.0-A (`target-cpu=generic`). Faster paths (crypto/CRC
  extensions, newer NEON, asm) are picked at runtime from HWCAP.
- Every hardware block has a generic backend: kernel-standard interfaces first (DRM/KMS or fbdev, evdev, ALSA,
  power_supply sysfs), vendor HALs through Treble where the kernel is not enough. Paths for one chip or maker are
  optional fast paths, never the only way in.
- Baseline vendor contract: Android 8 / API 26 Treble vendors (phones from about 2018 on); bionic sysroot API 26.
- Done = works through the generic path; the reference phone is a test device, not the target.
- Widened 2026-12-13, for the whole project: **every manufacturer and SoC vendor** (MediaTek, Qualcomm, Samsung Exynos,
  Google Tensor, Unisoc, HiSilicon/Kirin and others) and every vendor generation (Android 8 HIDL through AIDL-only, HALs
  in vendor APEXes). Differences are read from what the vendor ships (init scripts, VINTF manifests, binaries' symbols,
  kernel answers), never from vendor or device names in code. Each step's task file names which vendor kinds it covers
  and which not yet.

**D16 · 2026-12-12 · Crypto: post-quantum hybrid, formally verified code.** The one exception to D14 in shipped code.
- Signatures (apps, system images, updates): **ML-DSA-87 (FIPS 204) + Ed25519, both required**, so breaking one is not
  enough. ML-DSA-87 is the level CNSA 2.0 accepts for firmware signing.
- Key exchange (network, sync): **X25519 + ML-KEM-768** hybrid.
- Per-page hash tree: SHA-256 (hardware-accelerated on almost every arm64 phone; 128-bit post-quantum margin). The
  signed root covers the whole file.
- Implementation: **formally verified libcrux / HACL***, pinned, advisories checked in CI. Never self-written:
  CVE-2026-22705 (RustCrypto ml-dsa) leaked key bits through a hardware divide.
- Phones only verify. Signing keys live on developer/OEM machines; OEM keys in hardware tokens.

**D17 · 2026-12-12 · Display backends, in build order: fbdev → composer → KMS.** One `Display` trait, picked from what
the hardware reports (tasks/G1.md). fbdev: first pixels on the reference phone. `composer` (Treble HAL, own binder
client): the universal backend that makes D15 true. `kms`: mainline phones, new OEM devices, the host. `mtk-disp` only
later, as an optional fast path.

**D18 · 2026-12-12 · No symptom fixing; ground up and as universal as possible.** Find the cause and fix it in the
lowest layer every device shares. No delays, retries, magic offsets or per-device exceptions as fixes. Device
differences (sizes, strides, formats, buffer counts, timings) are read from the kernel/driver, never assumed. When the
cause is outside our code (a vendor driver lacks something), build the device-independent layer that removes the need.

**D19 · 2026-12-12 · Crypto stays verified; future-proof.** Confirms D16 over D18 for crypto. Added: every signature,
key and hash in every format carries an algorithm ID, so algorithms change without a format change; `xtask check` checks
advisories (RustSec, NVD, NIST PQC forum); constant-time verification (analyzers on the compiled code) for any crypto
path; keys rotate through a signed, revocable key list per trust root, with a compromise plan.

**D20 · 2026-12-12 · Native boot first: flash as fast as possible.** Replaces D12's order: M2 (Lumen boots as the OS:
own init as PID 1, own USB debug channel) comes before the simulator. Test boots go to RAM (`fastboot boot`) or
`recovery` first, then `boot` (D4), with backups and the stock way back.

**D21 · 2026-12-12 · Developer mode: adb + a control channel, built in.** Replaced by D22: an own `adbd` over USB and
TCP. Still standing: developer mode has a control service for logs, screenshots, input injection, state inspection,
start/stop apps, and an MCP endpoint so an AI agent can drive a real phone.

**D22 · 2026-12-12 · Our own developer bridge: `lum` + `lumd`, own protocol (replaces the adb part of D21).** Host CLI
`lum` and phone daemon `lumd` speak the Lumen bridge protocol (docs/LUMBRIDGE.md) over USB (FunctionFS vendor interface,
class ff/4c/01, found by class not VID/PID: any phone, any host with usbfs) and TCP (Wi-Fi). Nothing from adb. Dev
images: no auth yet. Release: off by default; pairing + session keys from D16 crypto, never self-written.

**D23 · 2026-12-12 · Three system modes + a security dashboard.** One system-wide switch:
- **Beautiful**: the full depth + motion look (D6).
- **Minimal**: the same UI with few animations and no eye candy, drawn as cheaply as possible (fastest, longest
  battery). So effects are always optional, never needed for layout or meaning.
- **Ultra secure**: deny by default, in and out. Per-app network allow lists (hosts/ports), no USB data unless allowed
  (charging only), the bridge (lumd) off, sensors (camera, mic, location) only for allowed apps, only signed apps from
  allowed publishers. Enforced by the kernel (seccomp, namespaces, firewall) and system services, not by asking apps.
- **Security dashboard**: a system app in plain language for non-technical users. Shows which app talked to which server
  and how much, who used camera, mic or location and when, what was blocked, whether updates and app signatures are OK,
  the current mode, and one-tap fixes. It reads the same event log the enforcement writes.

Details (UI, exact rules) are agreed when their milestones start (G2 for modes, M5/M6 for security).

**D24 · 2026-12-12 · Live debugging for app developers, through `lum`.** Planned; built as the app platform lands (M3+):
- `lum app run <dir>`: build, sign with a dev key, install, start, stream logs. `--watch` re-sends only changed `.lum`
  chunks on every save and restarts the app in under a second. UI-tree apps (D9) hot-swap their UI and keep state.
- Live inspectors: UI tree with sizes and touch targets, frame timing and dropped frames, CPU/GPU/memory per app,
  permission and network events (the D23 log).
- Native debugging: a debug server in dev mode (gdb/lldb remote protocol); symbolized crash reports pulled
  automatically.
- `lum shot`, `lum record`, `lum tap/swipe/type`, and `lum mcp` for AI agents.
- The host simulator runs the same app binary's logic, for testing without a phone.

Dev-only tools may use open source (D14); none exists in release images, and Ultra secure (D23) turns it off.

**D25 · 2026-12-13 · Open source, MIT OR Apache-2.0.** All Lumen code, at the user's choice; contributions under the
same terms. Publishing the repository (where, when) is a separate step the maintainer approves. Third-party code keeps
its own license.

**D26 · 2026-12-13 · MCP for developers and AI agents: computer now, phone later.** Now `lum mcp` on the computer
(stdio, any client), on MCP spec 2026-07-28 and compatible with older clients. Later, in developer mode, the phone
itself offers MCP over Wi-Fi, only to paired computers (D16 crypto), off in Ultra secure (D23).

**D27 · 2026-12-13 · Input stack (tasks/I1.md).** (1) The compositor reads input itself, on its own thread, through an
`Input` trait with backends `evdev` (every phone) and `host` (simulator); device classes and ranges come from the
kernel, touch is resampled to frame time. (2) `lum` and the MCP tools inject through **uinput** virtual devices, the
same kernel path as a finger. (3) The compositor recognises system edge gestures first; everything else goes to the app,
with one shared recogniser in the UI toolkit.

**D28 · 2026-12-13 · Clock policy: Lumen's own, frame-driven.** Without Android's vendor power services (D14) nothing
raises the clocks (CPU 900 of 2001 MHz on the reference phone). A `power` crate owns CPU frequency, core hotplug and GPU
frequency, with backends picked from what the kernel exposes: cpufreq / CPU hotplug / devfreq first, vendor GPU nodes
(e.g. `/proc/gpufreq`) only where devfreq is missing (D15). The compositor boosts on touch and during animation and
decays when idle; `device.toml` may only override limits.

**D29 · 2026-12-13 · Vendor APEXes: trusted as their partition.** APEXes in `/vendor/apex` and `/odm/apex` are mounted
without checking their own hash tree or signature: the phone's verified boot covers the partition, and Lumen does not
update them separately. If it ever does, that payload must first be verified (hash tree + signature, D16).

**D30 · 2026-12-13 · G2 renderer: cached layers on GLES 3.0 (tasks/G2.md).** (1) A retained scene tree: expensive
content (backgrounds, blur results, text, card faces) is drawn into cached textures only when it changes; each frame
composes those layers and redraws only changed rectangles. Handing moving layers to the composer's display planes comes
later as a fast path, decided by each vendor's validate answer, never assumed. (2) GLES 3.0 is the one baseline, behind
a renderer trait; Vulkan may follow where it measures faster.

**D31 · 2026-12-13 · Text: own CPU coverage rasterizer, Inter first, simple scripts first (tasks/G2.md).** (1) Our
exact-area-coverage rasterizer draws glyphs on the CPU into an atlas per size; the GPU only composes cached quads (D30).
Zoom scales the cached layer and settles with a sharp re-raster. (2) Inter (OFL) is the UI font; Noto Sans follows for
further scripts once shaping covers them. Font files are data; their parser is ours. (3) Shaping starts with simple
scripts (cmap, kerning, standard ligatures) behind a layout API built for a full OpenType shaper, a later step.

**D32 · 2026-12-13 · UI toolkit (tasks/G3.md).** (1) Declarative: `fn view(&State) -> View`, a tree of plain data diffed
against the last one, updating only changed layers; input becomes messages that change the state. The D9 protocol is
this tree serialised. (2) Layout: Row, Column, Stack, Scroll and a lazy List; one measure and one place pass. (3)
Implicit springs run by the compositor animate position, size, opacity, scale and colour; a released gesture hands its
velocity to the spring; Minimal mode uses quick springs. (4) Toolkit and shell share one process first (M1); the split
and protocol follow in M3.

**D33 · 2026-12-13 · (superseded by D34) Plain shapes are drawn directly, not cached (amends D30 (1); tasks/G3.md
G3.2).** Cards and other plain shapes would be drawn into each frame, because caching one looked costlier.

**D34 · 2026-12-13 · Cards stay cached; D33 is withdrawn (tasks/G3.md G3.2).** Measured on the GE8320 at 188 MHz, direct
drawing was slower (window frames 12.6 ms cached vs 16.8–24 ms direct). Cards are cached as D30 says; a card's flat
inside is painted with a trivial fill, only its edge ring with the full shader. Direct drawing returns only where it
measures faster (e.g. a stronger GPU).

**D35 · 2026-12-13 · Fading subtrees are composed as one group layer (tasks/G3.md G3.4).** While a view's own opacity or
scale animates, its subtree is painted once into one cached texture, a frame ahead, and composed as a single layer, so
fading children don't show through each other. At rest it splits back into its own layers (scrolling and changes inside
stay cheap). Reason: a fading window with a list blended 91 layers one by one (9 late frames, GE8320).

**D36 · 2026-12-13 · Layers that don't show yet are painted ahead over frames, within a budget (tasks/G3.md G3.7).**
Visible content is painted first; layers not showing yet a few per frame, within a per-frame GPU budget. A group fades
only once its cache is ready. A window may start appearing 1–2 frames later; no frame may be late for it. Reason: a
window open painted 36 layers in one frame (~28 ms GPU, GE8320).

**D37 · 2026-12-13 · A service name belongs to its declared owner (AUDIT.md S1).** `sm` and `hwsm` accept a registration
only from the vendor service whose init script declares the name (`interface` line, or its binary's registrations),
running as the user that script names; anything else is refused and logged. Read from what the vendor ships (D15).
Enforced, not warn-only.

**D38 · 2026-12-13 · Every Lumen daemon runs as its own user with limits (AUDIT.md S2).** Own uid, only the capabilities
it needs, no-new-privileges and a seccomp filter, for `sm`, `hwsm`, `lumd`, `shell` and every later daemon. Built once
in `lsys`, reused as the app sandbox (D10).

**D39 · 2026-12-13 · Init: a service table and one event loop (AUDIT.md proposals 1+2, S3).** Services run from a
declared table (binary, user, capabilities, seccomp profile, restart rule, what it must be ready before) on one epoll
loop in `lsys`. A service that ends is restarted with the reason logged; a crash loop stops and is reported (no silent
retry, D18). Lumen's daemons and the vendor's HALs use the same mechanism.

**D40 · 2026-12-13 · App IPC: own sockets, access only as handles (AUDIT.md proposals 3+4).** Apps talk to the system
over Unix sockets with fd passing and sealed memfd rings; both sides are generated from one schema file, every length
checked by generated code, the peer known from `SO_PEERCRED`. An app reaches nothing by name: the system hands it
everything as file descriptors and logs every grant in one place (the base of D23). Binder is only for vendor code.

**D41 · 2026-12-13 · Verified boot is built before apps (AUDIT.md proposal 5; gives D19 its place in the order).**
vbmeta read from the phone, dm-verity tables for the logical partitions, signed Lumen ramdisk: done before M3 starts,
without blocking the UI work in progress.

**D42 · 2026-12-13 · The developer bridge exists only in dev builds (AUDIT.md S7).** The unauthenticated `lumd` and the
`/tmp/lumen/` program directory are compiled in only with a `dev` feature; `xtask image` marks the image dev or release
and refuses a release image that contains them.

**D43 · 2026-12-13 · Renderer scaling: benchmark first (AUDIT.md P1).** A host benchmark at 100 / 1000 / 5000 layers
goes into BENCH.md; the scene lookups change only if it shows a problem.

**D44 · 2026-12-13 · Init's service table is code (task I2).** Lumen's own services are a typed table compiled into
`lumen-init`: no parser for it in PID 1, a wrong entry fails at build time. `/lumen/boot.conf` (from `xtask image`)
keeps only image-time switches: which services an image has, a different command line, the test-image limit. Vendor HALs
still come from the vendor's rc scripts.

**D45 · 2026-12-13 · How D38 is built (task I3).** (1) Each daemon has its own uid (and group) from a Lumen block no
Android or vendor range uses; the image build and init at boot check it against the vendor's uids. Vendor nodes are
reached only through groups the vendor's own rules name. (2) Seccomp is an allow-list per daemon (from its code plus a
measured run on the phone); any other syscall ends the daemon, init logs which one, and D39's restart rules apply. (3)
`lumd` stays root with all capabilities, the one written exception, until D42 builds it only into dev images.

**D46 · 2026-12-13 · How D37 knows the caller (task I4).** On a registration `sm`/`hwsm` ask init: "may pid P with uid U
register name N?". Init started every vendor service, so it answers from its own table. The managers stay unprivileged
(D38), and init records a pid before it reads the next line, so there is no race (D18).

**D47 · 2026-12-13 · How D41 is built (task I6).** (1) Trust is pinned at install: `xtask install` writes each logical
partition's dm-verity parameters and each vbmeta image's SHA-256 into Lumen's ramdisk; init maps every logical partition
with those values. No RSA check (outside D16's verified set); the ramdisk is the root. (2) A block that fails its hash
returns an I/O error for that block only (FEC corrects small damage first); it is logged and the phone keeps running.
(3) A partition with no vendor hash is mounted read-only and logged as unverified (D15). Both are later shown on the D23
dashboard.

**D48 · 2026-12-13 · The ramdisk part of D41: signed images (task I6).** `xtask` signs every release image with the D16
hybrid signature. Whatever installs an image (`xtask install` now, Lumen's updater later) refuses an unsigned or wrongly
signed one. At boot the ramdisk stays the root (D47 (1)): an unlocked bootloader does not check it, and relocking would
write `seccfg`, which is forbidden. Covers install and update, not physical access with fastboot.

**D49 · 2026-12-13 · How M3 is built.** (1) A thin slice first: one tiny sandboxed app end to end; then each part is
widened (node types, `.lum`, full SDK, the other samples). (2) The D40 schema is our own small text format with fields
numbered for versions; an xtask generator writes the Rust code and C header, and generated readers check every length.
(3) The UI is a retained tree plus edits: the app creates nodes once, then sends only edits. The system does layout,
motion, hit-testing and scrolling and sends input events back, so animation never waits on the app. (4) SDK: a C ABI and
header as the stable base, a thin safe Rust SDK on top, the 3 samples in Rust; one small C program proves the header.

**D50 · 2026-12-13 · Installed apps and storage.** (1) `userdata` is Lumen's: it may be wiped and used whole; the
never-write partitions stay untouched. (2) A separate daemon `appd` installs and starts apps: it assigns each app's uid
(8100..8900), keeps the list across boots, forks the app into its sandbox (D10) and hands its D40 socket to the shell,
which only draws. (3) The kernel checks an installed `.lum` page by page as it is read: loop device and dm-verity
(generic kernel parts), assets mmapped straight from it; fs-verity instead where the kernel has it. (4) `.lum`
signatures are hybrid as D16 requires (the D48 format), replacing D13's "Ed25519 signature".

**D51 · 2026-12-13 · Storage: ext4, own formatter, most secure encryption.** (1) userdata is ext4 (in every kernel,
D15), made by our own formatter (D14) on the phone when it finds no Lumen filesystem: at install and every factory
reset, no PC needed. (2) Two tiers. The whole partition is dm-crypt (AES-256-XTS), its random master key wrapped by a
hardware-bound TEE key, so system state (settings, alarms, the app list) opens at boot. Every user's and app's data is
fscrypt-encrypted under PIN-derived keys, sealed until the first unlock after each boot. Wrapped keys let protection
rise later without re-encrypting. (3) Hardware: the generic Treble HALs every phone ships (KeyMint/Keymaster,
Gatekeeper; Weaver where a secure element exists), over vendor binder. (4) Every PIN guess is entangled with a
non-exportable TEE key, so guessing needs that phone; Weaver or Gatekeeper rate-limit guesses in hardware. Argon2id (RFC
9106) stretches the PIN first, as defence in depth. No formally verified Argon2 was found (2026-12-13), so it is one
pinned, reviewed implementation, a named exception next to D16, used only on the PIN and its salt (a fault can weaken
the stretch, never expose a key). All encryption and key wrapping stays in verified code (kernel dm-crypt/fscrypt,
HACL*/libcrux, the TEE). A phone with no TEE key HAL gets only the Argon2id stretch and says so (D23 dashboard).

**D52 · 2026-12-13 · Encryption layer chosen by a self-test (amends D51 (2)).** MediaTek's dm-crypt (CONFIG_MTK_HW_FDE)
on the reference phone can hand the I/O to an engine that ignores the given key and data offset (A2, tested). So at the
first format Lumen checks that dm-crypt really writes standard AES-256-XTS under Lumen's key at the right place (one
test block, no names in code). Passes: dm-crypt as D51. Fails: userdata is ext4 over a plain linear map and fscrypt
carries everything: system state under the device key, users' and apps' data under PIN-derived keys (M4), after the same
kind of check on fscrypt. The header records the chosen layer. Such phones hide less metadata (file sizes, directory
shape); the PIN protection is the same.

**D53 · 2026-12-14 · Lumen's userdata code is the phone's vold; its dm-crypt node lives in /dev/block/vold/.**
MediaTek's kernel (mt6765 4.9 tree, devices/s25clone/HARDWARE.md) routes dm-crypt by the backing device's path: only
"vold"/"externdevice" reach the standard software dm-crypt, and fscrypt is always forced onto its inline engine once
that is ready. So, like AOSP's vold, Lumen maps userdata through `/dev/block/vold/userdata`, harmless on every other
kernel. The D52 self-test still decides; here it passes (proven on the device).

**D54 · 2026-12-14 · Inside a `.lum`, and whose signatures count (A3).** (1) The kernel-verified area is a read-only
ext4 image made by our `ext4fmt` (D51 (1)), followed by its dm-verity hash tree and a signed footer. appd mounts it
read-only, nosuid, nodev; binaries run and assets are mapped straight from verified pages. (2) Every app is signed by
its developer's own key (anyone can make one). The first install pins that key to the app's id; an update must carry the
same key, or a rotation signed by the old one. A store countersignature may come later as an extra, never a requirement.

**D55 · 2026-12-14 · Lockdown: debugging off, developer mode behind the PIN.** Release phones ship with every debug path
off (D42). A Settings switch that needs the PIN turns on an authenticated bridge (only PCs whose key the user approved
on the phone); it turns off at every reboot.

**D56 · 2026-12-14 · No-TEE phones: the PIN guards the whole disk (amends D51 (2) for phones without a hardware key).**
Where no TEE key HAL is found (securityLevel SOFTWARE counts as none), the whole-disk key is wrapped by a key stretched
from the PIN (Argon2id, D51 (4)): the phone asks for the PIN before /data opens, and nothing on it is readable without
it. With a TEE, D51's two tiers stand. Open, not decided: relocking the bootloader / clearing "OEM unlocking allowed"
(needs `frp`, and `seccfg` is never-write; tasks/S1.md).

**D57 · 2026-12-14 · Data safe without the PIN: guesses limited by hardware (any PIN length allowed).** With a hardware
key holder (TEE KeyMint/Keymaster, Gatekeeper, Weaver), the disk key needs the PIN entangled with a non-exportable
hardware key, and the hardware limits guesses, so a copied disk cannot be guessed offline; a software limit cannot stop
that. Next (before A3): find the reference phone's TEE, if it has one, so it gets a hardware limit too (found: D58).
Built now, before A3.

**D58 · 2026-12-14 · Phones without a TEE: chip key + RPMB counter + honest advice (S1).** The reference phone runs no
TEE. It has MediaTek's HACC engine, an AES block whose key never leaves the chip, and RPMB with its key held by ATF. On
such phones: (1) The disk key needs the PIN tangled with the chip key (Argon2id interleaved with chip-key AES, ~1 s a
guess, only on that phone), through a small Lumen kernel module (Rust, no C) that drives the block the device tree
names. It is the MTK backend of the generic `KeyGuard` trait; TEE phones use KeyMint/Weaver. (2) A guess counter in RPMB
(a restored disk cannot reset it) wipes the key after 10 wrong PINs. (3) The PIN screen shows how long the chosen PIN
holds against an attacker who can run code on the phone (MT6765 has a public boot-ROM exploit that can bypass the
counter; length is the defence). Not proven yet: that the chip key differs per phone (needs a second phone).

**D59 · 2026-12-14 · The boot PIN screen is drawn by lumen-init (S1 step 4).** Where the PIN keeps the disk key (D56,
D58), lumen-init itself draws the PIN screen and opens /data, before any vendor service starts. No other process sees
the PIN.

**D60 · 2026-12-14 · Setting the PIN, and testing behind it (S1 step 4).** (1) When lumen-init finds a disk key kept by
no guard (or a new disk) on a phone that can keep it under the PIN, the user chooses one (typed twice, with how long it
holds against guessing on this phone) and the same key is rewrapped: no format, no data lost. A header copied before
then still holds the key; a fresh key needs a reset. (2) Dev and release images ask the same way; agents type the test
PIN from `.private/test-pin` with `lum pin`, so every test boot runs the real path. (3) Newer phones get the stronger
guard they offer, hardware guess limits first (D57); the chip key + RPMB counter (D58) is the floor for the rest.

**D61 · 2026-12-14 · Wrong-PIN limit without RPMB; build only what this phone can test (S1 step 3; amends D58 (2)).**
With an unlocked bootloader (and MT6765's boot-ROM exploit) anyone can boot their own code and skip any counter, RPMB
included, so there a counter only stops guessing at the PIN screen. The count of wrong PINs therefore lives in Lumen's
userdata header (counted before each check, reset by the right PIN). After 5 wrong PINs each try waits 30 s, doubling (a
reboot restarts a wait in full); the 20th erases the header (the wrapped key) and discards the payload, and the phone
starts over with a new PIN. Where the guard's hardware limits guesses (TEE Gatekeeper, Weaver) the header count is not
used. TEE / secure-chip guards and RPMB wait for a phone to test them on, but must stay possible.

**D62 · 2026-12-14 · Developer mode for now (S1; how D55 is built until a Settings app).** (1) The boot PIN screen has a
"Developer mode" switch, off at every boot, effective only with the right PIN. When on, init shows a developer screen
after the PIN: connecting computers appear with their key fingerprint (`lum` shows the same), and Allow remembers that
key in /data. A Settings app takes this over later. (2) Dev images keep the open bridge (D42) and also run this
authenticated path, so it is tested; release images carry only the authenticated `lumd`, started only in developer mode.
(3) USB only; each PC proves its key with D16 hybrid signatures over a fresh challenge. Wi-Fi and an encrypted session
(X25519 + ML-KEM-768) come later.

**D63 · 2026-12-14 · No Android in the OS.** No Android program, service, tool or shell runs on a Lumen phone: not at
boot, not as a fallback, not in a test or debugging over the bridge (no `/system/bin/sh`, toybox, Android init,
servicemanager, ueventd, linkerconfig, …). Everything the OS or a test needs is ours. The one allowance (D14): the
vendor's drivers and HAL processes, with only what they load into their own process, started and answered by Lumen code.

**D64 · 2026-12-14 · How apps get handles (D40 made concrete).** (1) Files and photos: the app asks, the system shows a
picker, and the pick is the grant: only that file or folder, no permission dialog. Camera, mic and location: one system
prompt, remembered per app, can be undone in the security dashboard (D23). appd logs every grant. (2) First step: every
installed app gets its own private data folder as a handle at start, unasked; plus a generic "ask for a handle" message
in the app protocol. The first real kind is a picked file. (3) No openat2/RESOLVE_BENEATH on 4.9 kernels, so a directory
handle is only ever opened inside the app's own root, from a bind mount there: `..` cannot walk out. The system opens
file handles and passes them over the app's socket.

**D65 · 2026-12-14 · An app's own surface: CPU first, GPU later (D9's escape hatch made concrete).** Step 1: the app
draws with the CPU into pixel buffers the shell hands it (a sealed memfd, so the app cannot shrink them), shown as a
texture in the app's node, paced by frame callbacks. Works on every phone (D15) and keeps vendor code out of apps. Step
2, once step 1 runs: GPU rendering in the app's process as the fast path (a GPU handle from the system, dma-bufs
composited with fences).

**D66 · 2026-12-14 · App surfaces: zero-copy CPU before GPU in the app.** A surface's two buffers are dma-bufs from the
kernel's generic allocator (dma-heap, ION) when the shell's GPU driver imports them (EGL_EXT_image_dma_buf_import), so
the shell composes them with no upload. The app still draws on the CPU. The shell does the cache syncs and returns a
buffer only after the GPU finished every frame that read it. Where no allocator or import works, the D65 memfd + upload
path stays. No vendor code in app processes. D65 step 2 waits until an app needs it.

**D67 · 2026-12-14 · M4 starts with battery + status bar.** Charge, charging state, health and temperature come from the
kernel's standard `power_supply` class (D15), shown in a status bar with the clock and a low-battery warning. Wi-Fi,
audio, lock screen + notifications and calls/SMS follow; each is agreed with the maintainer before it is built.

**D68 · 2026-12-14 · Always the best way, for all phones and manufacturers (rule for the whole project).** Every choice
takes the way with the best result on every phone of every manufacturer: never a rough fallback because it is simpler,
never a way that only fits the reference phone. When vendor hardware gives its best result only through the vendor's own
driver code (a kernel driver plus its userspace half), Lumen uses it, started the generic way (D63: from the vendor's
init script, as the user, groups and caps it names), picked from what the kernel reports, never from a phone list.
Device safety rules stay absolute (never nvdata, persist, etc.). First case (D67): MediaTek's battery driver reports no
charge until its fuel-gauge daemon runs, so Lumen starts that daemon, not a voltage estimate. Its nvram helper (writes
calibration to nvdata) is never started.

**D69 · 2026-12-14 · Change PIN on the boot PIN screen; the test phone's PIN is 1234.** A "Change PIN" switch under the
keypad: the current PIN, then the new one twice; the same data key is rewrapped (no data lost, no format). A wrong
current PIN counts like any wrong PIN (D61). A power cut leaves the old or the new PIN working, never neither. An old
header copied before the change still opens with the old PIN (a fresh key needs a reset). Settings later calls the same
code. The test PIN (test data only) is kept in .private/test-pin for `lum pin`.

**D70 · 2026-12-15 · B1 step 2: screen sleep + suspend; screen off after 1 minute.** With no touch the screen dims, then
turns off after 1 minute (a setting later): backlight through the kernel's LED/backlight class, panel through the vendor
composer's power mode. The power key turns it off and on. With the screen off the phone suspends to RAM through the
kernel-standard `/sys/power/state` with the `wakeup_count` handshake, and wakes on the power key, the charger or an
alarm. Off-mode charging and power-off at empty come later.

**D71 · 2026-12-15 · B1 step 3: clean power-off; a short notice before turning off at empty.** Holding the power key
opens a menu with Power off and Restart. When the battery is empty (the kernel reports 0% and no charger feeds it) the
phone turns itself off, showing "Battery empty, turning off" full-screen for about 2 seconds. Either way apps and
services are stopped and /data is synced and unmounted first. The charging-while-off screen comes after this step (its
own decision: it touches the boot path).

**D72 · 2026-12-15 · B1 step 4: a charging screen when plugged in while off.** When the boot loader's reason says a
charger started the phone, init shows a charging screen (battery level, animation) instead of starting the full system,
starts only what charging needs (the battery's driver half), lets the screen sleep, and starts the full system when the
power key is held. Unplugged there, the phone turns off again.

**D73 · 2026-12-15 · The device's boot logo may be written.** `logo` joins the partitions Lumen may write (with boot,
recovery, super/system, userdata). xtask builds the image from Lumen's artwork in the format of the phone's own logo
partition, backs the partition up and verifies by read-back, as for boot. Each vendor's logo store is a backend
(MediaTek `logo` first; others when a phone of theirs is here).

**D74 · 2026-12-15 · A live home background drawn on the GPU.** A modern abstract scene (soft light shapes in depth)
drawn by Lumen's renderer, moving slowly, with parallax as home scrolls and apps open. It moves only while seen: no
frames when nothing changes for a while, none with the screen off. The look may be designed and previewed in Blender.

**D75 · 2026-12-15 · Lumen's boot splash is animated in code.** init draws Lumen's light mark itself (no image files):
it blooms at start, breathes while the system starts, and flows into the PIN screen. Sharp at every resolution, the same
on every phone.

**D76 · 2026-12-16 · Wi-Fi (tasks/W1.md).** (1) Bring-up without Android: Lumen's own property service in init stores
the properties vendor processes set through their libc and runs the vendor scripts' `on property:` blocks, because every
maker chains connectivity (Wi-Fi, BT, GPS, modem) this way. (2) The vendor's wpa_supplicant (a vendor HAL process, D63)
is driven through hostap's control socket; Lumen starts it and picks the socket path. The chip is powered through the
vendor's Wi-Fi HAL (IWifi); DHCP, netlink and DNS code is Lumen's own. (3) Step 1: the stack, a status icon and a
network list; passwords from the computer (`lum wifi`). Step 2: an on-screen keyboard (its own design, asked first).

**D77 · 2026-12-16 · Which vendor boot steps Lumen runs (W1).** On every phone init runs the hardware setup of the
vendor's scripts, for the boot events (in Android's order) and for `on property:` blocks when their condition holds:
loading modules, writing settings, making folders, ownership and modes, links, setting properties. It starts the
vendor's early hardware class (`early_hal`: firmware loaders, keymaster) at boot. Every other vendor service stays on
demand (D3); programs on /system never run (D63); Android-only steps (SELinux labels, mounts Lumen owns, `exec` of
system tools) are skipped and logged once.

**D78 · 2026-12-16 · One vendor edge (chose the recommended option).** Lumen's own code never uses Android names,
properties or protocols. Everything Android-shaped sits in the vendor edge, which translates for the vendor's drivers
and HALs and for what the bootloader hands over: the crates binder, composer, vintf, apex, sm, hwsm, vendorrc, props,
gles (the vendor's GPU driver), in init the modules vendor, hal, vendorboot, propsvc, logsink, and the sensors crate's
hal module (D130). Each says so in its first doc line ("Vendor edge (D78)"). The rest of Lumen asks in Lumen's terms
(e.g. `system_up` for Android's `sys.boot_completed`). Formats the hardware itself uses (boot image, LP metadata, AVB,
evdev) are not Android-shaped protocols and keep their own crates.

**D79 · 2026-12-16 · Vendor calibration data + vendor helpers (W1).** (1) The vendor's data partitions its fstab mounts
under `/mnt/vendor/` (calibration and MAC addresses: MediaTek nvdata, nvcfg, protect; Qualcomm persist) are mounted
read-only at the `fs` event, for its drivers and helpers. The block device is first made read-only in the kernel
(BLKROSET) and the journal is never replayed (`noload`): nothing is ever written there; the never-write list stays
absolute. (2) In `on property:` blocks that the vendor's own processes trigger, `start`/`restart` of a program on
/vendor or /odm starts it (MTK: `wlan_assistant` hands the Wi-Fi calibration to the driver). Never a program on /system
(D63); USB stays Lumen's. Other vendor services stay on demand (D77).

**D80 · 2026-12-17 · Clients of the vendor's HALs start once the drivers' helpers have reported (W1).** Services of
stage *Settled* (wifid) start when every service manager is ready, no vendor one-shot of the boot still runs, and
every **driver helper** has reported: set a property (MTK: `vendor.mtk.nvram.ready=1`) or ended. A driver helper is
read from the vendor's scripts: a daemon started in the same `on` block that loads a kernel module (MTK:
`wlan_assistant`, next to the Wi-Fi driver's `insmod`). No names in code; a helper that never reports holds its
clients back and is logged. (Amended by D112, widened by D113.)

**D81 · 2026-12-17 · The on-screen keyboard is the shell's own sheet (W1 step 2).** Drawn with the UI toolkit (D64):
no keyboard process, no extra surface, no key events to apps. Text stays in the shell until handed over finished (a
Wi-Fi password only to wifid; apps get text through the app protocol later). First layout: QWERTY with shift (once /
lock), number and symbol pages covering printable ASCII, repeating backspace, show/hide for passwords. Other languages
and layouts later.

**D82 · 2026-12-18 · Who may set which property: the vendor's own SELinux policy, read, not run (AUDIT S11).** init's
property service answers a vendor process as Android's SELinux would, from the policy files the partitions ship (the
platform's, its mapping for the vendor's version, the vendor's and odm's): `file_contexts` and type transitions (or
the script's `seclabel`), `property_service set` rules, `property_contexts`. A forked process has its service's
domain, or the transition for the program it runs. Enforced from the first version, each refusal logged. Lumen's own
services are not in that policy: they keep the uid rule.

**D83 · 2026-12-18 · The shell is an init service in the image, with its own uid and measured limits.** It ships in
`/lumen/bin/` (the vendor linker namespace for Lumen programs); init starts it once /data is open and the vendor's
boot has settled (stage changed by D112) and restarts it like every service (D39). It has a Lumen uid (D38), only the
capabilities and system calls it is measured to use (`systrace`), and reaches only the GPU, input, composer,
backlight, sleep and the sockets of the Lumen services it talks to (power menu, Wi-Fi, apps), each granted to its uid
by name, not by being root.

**D84 · 2026-12-18 · A lock screen on every wake, unlocked with the PIN.** It shows clock, date, battery and Wi-Fi
over the live sky; a swipe up shows the PIN pad. lumen-init checks the PIN with the boot guard (D56–D58: same key
derivation, about 1.7 s a try, same wrong-PIN count and limit); the shell never holds or compares it. Nothing behind
the lock (apps, Wi-Fi list, power menu other than off) is reachable until it opens.

**D85 · 2026-12-18 · Home screen: icons and a glass dock.** (Replaced by D123.) Only installed apps, as named icons in
a grid with a dock of four favourites, over the live sky (D74). No placeholder apps.

**D86 · 2026-12-18 · An app ships a vector icon.** A `.lum` app (D54) may carry a small vector icon (our own compact
format, read as foreign bytes) that the shell draws sharp at any size. Without one it gets a tile with its initial,
coloured from its id.

**D87 · 2026-12-18 · Change PIN and developer mode move to Settings; the PIN after boot is typed in the shell.** (1)
The boot PIN screen only asks for the PIN (or has a first one chosen); its two switches go (amends D62 (1), D69). (2)
Settings is a system screen inside the shell, opened from the home, no app sandbox: Wi-Fi, Change PIN, Developer mode,
About. (3) After boot the shell draws the PIN pad, hands the digits once to lumen-init over a socket only the shell's
uid may use, then wipes them; init checks them with the boot guard, same count and limit (D61), and changes the PIN
with the same code (D69). Amends D59 for after boot: the shell sees the PIN while it is typed. (4) Developer mode is
turned on in Settings with the PIN and lasts until the next restart (as D62); computers asking to connect appear there
with Allow, in place of init's developer screen.

**D88 · 2026-12-18 · Everything an app does goes through the SDK, with a full-custom path.** An app reaches the system
only through the SDK (D49). Every capability, present and future (calls, sound, sensors, …), comes both as a
ready-made part and as a way to do it all yourself, so games and unusual apps can do anything. Text input: a system
text field, and the raw path (the keyboard's keys and text, touch, own pixels, D65).

**D89 · 2026-12-18 · The app SDK: one SDK, two mixable layers.** (1) The UI kit: the app describes its UI; the system
draws, lays out and animates it (D49's tree; a slow app never drops a frame). A full set of parts (text field, lists,
images, toggles, sliders, sheets, a page stack, tabs) and a declarative Rust API that sends only the changes. (2) The
surface: the app draws its own pixels (CPU now, D65/D66; GPU with OpenGL ES first, Vulkan next where the vendor ships
it), with raw input (every touch with ids and timestamps, keys, keyboard text on request), frame timing, full screen
and keep-awake; sound and sensors as they arrive. A surface is a node of the tree: both mix in one app over one
connection, in the C ABI too. (3) Order, after D96: typing, raw touch and full screen, widget set and API, GPU in
apps; telephony later.

**D90 · 2026-12-18 · Lumen is the defence for the age of AI attackers (rule for the whole project).** Every design
assumes an attacker who finds bugs by machine, at scale: least code and privilege, nothing reachable by name, no
secret stored unwrapped, verified new technology (post-quantum hybrids D16, hardware keys) wherever it works, fast
signed updates, and builds anyone can reproduce and check. A protection counts only when every phone has at least a
generic floor of it. The rules live in CLAUDE.md ("Built as the defence", "Honest status"), the open work in AUDIT.md
(audit 2026-12-18).

**D91 · 2026-12-18 · "All phones" is proven by a vendor corpus and a virtual phone (AUDIT U1).** Host tests run every
vendor-edge reader over public firmware of about ten phones (Tensor, Qualcomm, Exynos, Unisoc, MediaTek; Android 8 to
16; one and two slots; HIDL, AIDL, APEX), kept outside the repo, and report what each would get. The image also boots
in an arm64 virtual phone (GKI + KMS path). A step is done for all phones only when both pass.

**D92 · 2026-12-18 · Vendor code is confined by the vendor's own SELinux policy (AUDIT S15).** Lumen loads the policy
the partitions ship into the kernel, compiled by our own compiler (D14) with Lumen's domains added, enforcing; no
Android program runs (D63). Every HAL is held as its maker tested it, on every phone.

**D93 · 2026-12-18 · Boot trust: Lumen's own AVB key where the phone accepts one (AUDIT S14; answers D56's open
point).** xtask signs boot/vbmeta with it. Phones that accept a user key are relocked on it, with the disk key bound
to the verified-boot state through the hardware keystore. Phones that cannot (the reference phone: `seccfg` stays
never-write) say so on the dashboard (D23).

**D94 · 2026-12-18 · The signed system updater comes before M5 (AUDIT S19).** A signed (D16), rollback-safe system
update is built after the critical audit fixes and the GKI work, before the second-phone milestone. The dashboard
shows the vendor patch level Lumen cannot fix.

**D95 · 2026-12-18 · An app image is proven plain before the kernel mounts it (AUDIT S27; adds to D54 (1)).** appd's
own strict reader first proves a `.lum`'s ext4 image is exactly the shape Lumen's `ext4fmt` writes (no journal, extent
trees, xattrs or hashed directories, every block accounted for); anything else is refused. The kernel's ext4 code
never sees a shape a stranger chose.

**D96 · 2026-12-19 · The app life cycle is designed before more SDK is built (AUDIT FL5; goes before D89 (3)'s
order).** Settled by D139.

**D97 · 2026-12-19 · The shell is split (AUDIT FL6, with FL2 and FL3).** A compositor library (frame loop on `lsys`'s
event loop, app windows and surfaces), the system screens as modules on it, the dev/test harness as a dev-only
program. Proven by the same frame measurements as before.

**D98 · 2026-12-19 · Who does what after the audit.** The audit's safety and low-level items (init, lsys, sandbox,
storage, crypto use, boot, event loop and frame pipeline, build gates) come first, by whoever leads the work, each
proven on a device. Higher-level work (system screens, apps, SDK widgets, docs) becomes task files in docs/tasks/ that
anyone, or a smaller AI model, can pick up.

**D99 · 2026-12-19 · At least as compatible as LineageOS (more is better).** Every model LineageOS officially supports
must run Lumen through the one generic image (D15), and so must newer phones Lineage does not support. Its device list
is the checklist for the vendor corpus (D91). Phones that shipped with or were updated to Android 8 or newer come
first; phones from before 2017 without a vendor partition in a later release. Support may arrive release by release; a
release says honestly which phones it was proven on.

**D100 · 2026-12-19 · A user or group name the phone states no id for gets a private one.** Makers compile names into
their own Android (`aoad` on Pixel 6 and 9, `bridge_rw` on a Samsung) and no file gives the number. Lumen gives such a
name an id from a block Android leaves unused (4000-4999), worked out from the name alone, never one a file of the
phone gives another name, and logs it. Not chosen: reading the number out of Android's C library (depends on its inner
layout, ends with Android's system partition); skipping the rule or group.

**D101 · 2026-12-19 · `init_boot` may be written.** Phones launched with Android 13 or newer keep the generic ramdisk
there; Lumen's goes there too. The may-write list is now `boot`, `init_boot`, `recovery`, `super`/`system`,
`userdata`, `logo` (D109 adds 32 bytes elsewhere). `vendor_boot`, `vendor_kernel_boot` and everything else stay
never-write: Lumen only reads the vendor's ramdisks. (The reference phone has no `init_boot`.)

**D102 · 2026-12-19 · One installer for every phone: `lumen-install`.** A release is the signed ramdisk (the same file
for every phone) and the installer, which builds the image on the user's computer from the phone's own boot image (the
maker's factory download, or a backup): nothing a maker wrote is redistributed. (1) A program of its own with Lumen's
own fastboot client, on Linux first, then macOS and Windows. (2) Four steps a user can stop after. `check` says what
is known about the model, writing nothing. `try` starts Lumen once from memory where the bootloader allows it, writing
nothing, with a time limit that returns to the old system. `install` writes `boot` or `init_boot` only on models
marked proven, after keeping the original image, and says plainly that user data is erased. `restore` writes the
original back. (D108 adds a written try and `install` on untested models.) (3) A model's support level (proven, try
only, unknown) comes from `devices/` and the firmware check, never a guess. (4) A ramdisk without the project's hybrid
signature (D48) is refused; release files are signed on the maintainer's machine, never in CI (D16). (5) Unlocking the
bootloader stays the user's own explicit step; the installer explains it and what it erases. Not chosen: a web page
that flashes (WebUSB: a language D2 excludes, Chromium only); prebuilt images per model (redistributes makers'
kernels, against D15).

**D103 · 2026-12-19 · Lumen's programs live on the system partition, proven block by block (AUDIT U10).** Some phones
have under 2 MiB spare in the boot image. (1) The ramdisk keeps `lumen-init` and what it needs to reach storage. (2)
Everything else is one read-only image: a logical partition in `super`, or the `system` partition on phones without
`super` (this second part changed by D107). (3) init opens it only through dm-verity with the root hash from the
signed ramdisk (D48); a block that does not match is an I/O error, never executed. (4) It is there before the PIN is
typed. Attacker stopped: one who can write the system area but not forge the project's signature. Not chosen: an image
file on the data partition (locked until the PIN, gone with a data wipe); both ways at once (two paths to secure).

**D104 · 2026-12-19 · Per-phone parts of the boot image: plain values from the installer, never code (AUDIT U14).**
The installer reads what differs from the phone and puts it in front of the signed archive (as the try settings,
D102). (1) init takes from there only a short fixed list of plain values (today: the hash-tree values of the maker's
partitions, the restart-flag partition's name) and ignores every other line. (2) Programs and kernel modules run only
from project-signed archives or the image of D103. (3) Without the front part (D47 (3)), or when its values describe
another image than the partition holds, the maker's partitions are mounted unverified and the log says so; a line that
does not read leaves its partition unmounted. Attacker stopped: one who edits the unsigned part gains no code
execution and cannot widen what init accepts. Not chosen: a per-phone key made by the installer (protects only where
the bootloader can be relocked with an own key); a project-signed file per model (against D15).

**D105 · 2026-12-19 · The programs image arrives through Lumen's own set-up mode (D103).** A bootloader's flashing
mode cannot write inside `super` on most phones. (1) When init finds no programs image that matches the signed root,
it starts set-up mode instead of the system: a screen that says so, and one receiver that takes the image from
`lumen-install` over USB. (2) The receiver makes room in `super` (or uses the place D103 names), writes the image, and
restarts into the system only after reading it back against the signed root. (3) It accepts nothing else: PC and cable
are not trusted. Attacker stopped: one at the USB port during set-up cannot plant programs. (4) Updates use the same
path. Not chosen: flashing a whole new `super` from the PC (needs every maker's full download, rewrites the maker's
partitions); the maker's recovery tools (Android programs, D63; differ per maker).

**D106 · 2026-12-19 · First start: welcome, PIN, Wi-Fi, ready; in two parts with one look.** Shown once, on a phone
whose data partition has no PIN yet. (1) `lumen-init` draws Welcome and "choose a PIN". (2) Joining Wi-Fi (can be
skipped) and a short "ready" screen follow as a system screen in the shell, with its privileges only. (3) The seam is
not seen: same type, colours and motion. (4) Nothing that protects data can be skipped, nothing is sent anywhere,
everything else stays in Settings. Not chosen: all of it in init (more code at the highest privilege, D90); a fuller
flow with language and time zone (no system support yet).

**D107 · 2026-12-19 · Phones without `super`: Lumen's programs lie at the end of the data partition (changes D103
(2)).** `system` there holds the maker's libraries the drivers load, so it cannot be overwritten. (1) On a phone with
no table of logical partitions and no partition named `lumen`, the last 64 MiB of `userdata` are kept for the programs
image; the encrypted data ends before them. (2) Opened as in D103 (3), before the PIN. (3) Lumen's own erase keeps
them; a wipe of `userdata` from the bootloader removes them, and the phone then waits in set-up mode (D105). (4)
Set-up writes there only when no Lumen data reaches into that room. This can be the first write to the data partition
of a phone coming from another system, so the installer must say that installing erases the phone's data. Not chosen:
`cache` or the other slot's `system` (two ways to prove, destroys the maker's fallback system on two-slot phones);
everything in the boot image there (rules out phones with a small boot partition).

**D108 · 2026-12-19 · A try that can be written: only the start-up partition, everything else read-only (adds to
D102).** Most bootloaders start nothing from memory. (1) `lumen-install try --write` writes Lumen's signed start-up,
with the try settings in front, to `boot` or `init_boot` and nothing else. (2) That start runs in try mode until its
time limit: every storage device read-only in the kernel, the data partition never opened, no program can hold
CAP_SYS_RAWIO, no raw-command nodes (`bsg`); Lumen's programs are received into memory and proven against the signed
root. (3) Allowed on a model Lumen was never tested on, with a plain warning: this is how a model gets tested. (4)
`restore` writes the phone's own start-up image back (the file given to the installer, kept beside it; on two-slot
phones to the slot it was kept for, which is made the starting one). `install` after a try is the step that erases
data; on an untested model it needs `--untested-model`. Attacker stopped: none new. Honest limits: the bootloader may
write its own log partition in fastboot mode (seen on the reference phone); raw commands by the maker's kernel drivers
are not covered; two-slot phones are unproven. Not chosen: a try from `recovery` (not every phone has one; kept as a
later extra).

**D109 · 2026-12-19 · The boot-command block is on the may-write list, its first 32 bytes only (closes S26).** A
restart into recovery leaves "boot-recovery" in the bootloader's command partition (`misc`, `para` on MediaTek; the
name comes from the image's settings), and every later start then goes to recovery. At start init writes 32 zero bytes
there only when it begins with "boot-recovery". Nothing else there is ever written, and nothing at all in try mode.
Not chosen: never writing it (the phone would stay in recovery).

**D110 · 2026-12-19 · The app kit: the system's style is data, apps name roles, parts are SDK code (builds D88,
D89).** (1) One style for the whole system (`crates/graphics/style`), the same for the shell, the PIN screen and every
app: typed tokens (colour roles, type scale, spacing, radii, elevation, springs) and modifiers the user sets
(dark/light, accent, contrast, text size, roundness, motion). (2) In the app protocol a colour, text style or spring
is a role the system resolves (restyled live) or a raw value, mixed per node. (3) The shell gets few primitives (box,
label, image, surface, text field, scroll list, gestures, state looks); buttons, toggles, sliders, sheets, tabs, page
stacks are SDK code built from them, each replaceable. Why: least code in the trusted process (D90), and the system's
parts can do nothing an app's own cannot (D88). (4) A declarative Rust API (`view` from state, diffed in the app's
process) over the retained protocol; the retained calls and the C ABI stay. (5) An app may ship token overrides; the
user's access choices (contrast, text size, reduced motion) always win. Plan: docs/tasks/K1.md. Not chosen: widgets as
shell primitives; a web-style stylesheet language (an interpreter, D2).

**D111 · 2026-12-19 · Phone health: one dashboard for system and security, a system screen, protections first (builds
D23, D90).** (1) A sentence on top, every protection with what it is on this phone, then the system's numbers; a tap
opens a protection in depth (who it stops, what the owner can do, the exact facts). (2) Four levels: on, weak,
missing, not known. What the system cannot read is "not known", never "on". (3) A system screen now (Settings, Phone
health): the facts come from one read-only report by lumen-init (`health` request on the PIN socket, the shell's uid
only, never while locked), so the shell gains no right. It can become a kit app later. (4) First version: protections
and system numbers. Activity (who talked to whom, sensor use, what was blocked) is shown as not recorded until the
event log exists (AUDIT FL8), the next step. Plan: docs/tasks/H1.md. Not chosen: two dashboards; waiting for the app
kit; the event log first.

**D112 · 2026-12-19 · The shell starts with the service managers, not behind a driver's helper (amends D80;
docs/SPEED.md finding 2).** D80's wait is for **clients of the driver being brought up** (wifid). The shell uses only
HALs started when asked for (composer, allocator), so it starts once every service manager is ready (stage
*Managers*). Read from what the service is a client of, no names in code.

**D113 · 2026-12-19 · Vendor drivers are brought up as Android does it, or better; driver helpers start at boot
(widens D68, D80).** Do it as LineageOS does; do not reinvent what is proven (docs/DRIVERS.md). Lumen's own code gives
the vendor's drivers what Android's init gives them: the scripts' service options, the control groups they name, the
kernel settings a vendor kernel is tuned for. At boot Lumen starts the vendor services that **feed a kernel driver**
(thermal policy, sleep controller loader, calibration, battery data, display tuning), read from the vendor's scripts,
not only those the kernel reports waiting for. HALs stay on demand. The maker's loggers and crash collectors are never
started. No Android program runs (D63). (Narrowed by D116.)

**D114 · 2026-12-19 · Calibration partitions stay read-only; the vendor's daemons write to a copy.** The maker's
calibration partitions (MTK: nvdata, nvcfg, protect) are mounted read-only and never written (device safety). Daemons
that save state there (calibration, battery learning) see a writable copy on Lumen's encrypted data.

**D115 · 2026-12-19 · Installed: every partition but Lumen's own is read-only in the kernel.** From the moment its
node exists, each storage partition is held read-only (BLKROSET), except Lumen's data and the partition the logical
partitions are mapped from. Lumen's own writers (the installer through the bridge, the boot-command clear, the
partition table) lift the hold for their one write. It stops ordinary writes of a vendor daemon running as root (the
calibration daemon is made to write `nvram` and `proinfo`), not an attacker who is root. Only then is the calibration
daemon started (since D116 not at boot).

**D116 · 2026-12-19 · As few maker programs as possible; Lumen's own code, with open source as example and proof.** A
maker's program runs only when a driver does not work without it and Lumen cannot do its job itself; each one has its
need and proof written down (docs/DRIVERS.md section 9). Where open source (LineageOS device trees, kernel sources)
shows the interface, Lumen does the job in its own small code, written as foreign-bytes code. A maker program that
must run gets the least it needs (user, capabilities, what it can write; D90). Narrows D113: "the helpers Android
starts" is not a reason to start one. The calibration daemon is not started at boot.

**D117 · 2026-12-20 · Init: the kernel's device events and firmware requests have a thread of their own.** A driver
loaded by init's one loop (D39) waited for firmware from that same busy loop, up to 60 s a file. The thread makes the
nodes, answers firmware requests and wakes what waits for a device. Narrows D39: the loop stays the one place for
processes, services and shutdown; nothing the kernel may wait on is served from it.

**D118 · 2026-12-20 · A debug phone may run without a PIN.** So a phone debugged over Wi-Fi comes back by itself after
a restart (a PIN keeps the saved network closed until typed). Only a dev image can be told so: `pin=off` in its
settings, written by `xtask` when the private file `.private/no-pin` exists; a release init never reads it. The PIN is
typed one last time, then none is asked for or chosen. Such an image has an open root bridge on USB anyway, so its
data was never protected from whoever holds the phone; the boot log says "DEBUG PHONE" at every start. An image
without the switch asks to choose a PIN again and moves the key under it (D60). Narrows D56 ("every phone chooses a
PIN") for debug images only.

**D62 (3), built 2026-12-20.** The bridge on a network: `lumd --net` (port 5039), `lum` with `LUM_NET`. Every session
is encrypted (X25519 + ML-KEM-768 into HKDF-SHA-256, ChaCha20-Poly1305 records, all libcrux) and must sign in with an
approved key, in dev images too; the signature is tied to the session's key exchange, so someone in the middle cannot
pass it along. For a network session release images ask for the developer switch at each start; dev images do not
(their USB bridge is open anyway). Not built: a key of the phone's own, so the computer does not yet know which phone
answered.

**D119 · 2026-12-20 · A program in a crash loop is started again after a growing wait, never left stopped (audit
O7).** A stopped shell or bridge means a dead or unreachable phone. From the fifth end within 60 s on, init starts the
program after 1 s, 2 s, 4 s … up to 60 s, Lumen's and the maker's alike, each time with a log line naming the ends; a
run of 60 s resets the wait. This is no retry of a call (D18). Replaces D39's "a crash loop stops".

**D120 · 2026-12-20 · Asleep, Wi-Fi stays connected and only packets for this phone wake it (audit O8).** Every
broadcast woke the sleeping phone (41 sleeps in 100 s). It stays joined, so messages and notifications arrive, and
Lumen tells the Wi-Fi driver what may wake it: first the kernel's own wake-on-wireless interface (nl80211); a maker's
driver command only on a phone that offers nothing else, in the vendor edge (D78), picked from what the driver reports
(D15). Lease times are counted across sleep. Until this was built a debug image stayed awake while its network bridge
listened. Task: tasks/W2.md. Not chosen: leaving the network during sleep.

**D121 · 2026-12-20 · The look: living light (deepens D6).** Panels are glass that bends what lies behind at its
edges, with highlights that move as the phone tilts. One light source lights the whole system and every app, so
shadows and depth agree everywhere (D49). A weaker GPU gets a simpler glass picked by measurement; 60 fps stays the
floor (D5). Research: docs/tasks/V1.md. Not chosen: calmer frosted glass only; flat colourful shapes (Material 3
Expressive's way).

**D122 · 2026-12-20 · Navigation: the phone is one continuous space.** Home, open apps, the app switcher and Settings
are places in one depth, reached by zooming and swiping. Every motion can be caught and reversed mid-way. What is
tapped morphs into what it opens, across apps too: an app marks the node that stands for a thing, and the system
carries it into the next screen. Not chosen: separate screens with slides and fades.

**D123 · 2026-12-20 · Home: live cards above an app library (replaces D85).** On top, live glass cards (next event,
music, messages, timers). Apps send data only, in a fixed shape the system checks (foreign bytes); the system draws
the card, so no app code runs on the home (D90, battery). Below, all apps as one scrollable library with search. The
card protocol is designed with the app life cycle (D96) and completed by D140. Not chosen: D85's grid and dock
restyled; cards with search only.

**D124 · 2026-12-20 · Feel: motion, haptics and sound from one token set.** Every spring, snap and state change has a
matching subtle haptic and an optional soft sound, made from its motion's tokens (D110): apps get them with no code
and the three stay in step. Haptics come with the first vibrator backend (kernel force-feedback or the vendor's
vibrator HAL, D15); sounds when audio exists. Not chosen: haptics only; visual only.

**D125 · 2026-12-20 · SDK: describe the screen, the system adds the rest; live reload for developers (builds D89, D110
(4)).** An app is Rust state and a view function; motion, glass and light, morphs, haptics, dark and light, and access
needs come from the system with no extra code. In developer mode a changed app build on the PC replaces the running
one within a second, its state handed over, over the approved debug session only (D62); a release phone has no such
path. Not chosen: the SDK without live reload.

**D126 · 2026-12-20 · The first signature parts: morphing sheet, lifted context menu, large title into a glass bar,
glass tab bar.** All four, as SDK kit parts on the system's primitives (D110 (3)), each replaceable by an app's own.

**D127 · 2026-12-20 · Living type.** Inter as a variable font, read by Lumen's own rasteriser (D31): weight and size
move on the same springs as everything else, sizes picked for the screen so text stays sharp. Not chosen: fixed
regular and semibold faces.

**D128 · 2026-12-20 · Colour follows light and time.** The live sky (D74) passes through dawn, day, dusk and night
with the real sun where the phone is, computed on the phone from the time zone or a place the owner gives (no network,
no location permission; completed by D138). The accent and glass tint come from the sky or the owner's photo, always
at the contrast D110 guarantees; a pinned accent stays possible. Not chosen: an accent picked by the user only.

**D129 · 2026-12-20 · A standing hunt for assembly wins (sharpens D2, D5).** The hot CPU paths are profiled on the
cheapest supported phone (glyph rasteriser, the CPU path of blur and glass, image decode, the sky, memory copies,
protocol encode/decode) and rewritten in hand-written ARM NEON (SVE where present) wherever a measurement shows a gain
of 2x or more (under 2x: D134). Each keeps its Rust version as the reference: a test checks both give the same output
on random and broken input; the timing goes in docs/BENCH.md. Extras are picked at runtime by HWCAP (D15). Never the
crypto primitives (D16). GPU-bound work is not a target. Scope (maintainer, 2026-12-20): UI and system code (renderer,
toolkit, text, shell, init, system services), not dev tools, tests or apps. Rewrites only at logical steps and on the
maintainer's request. The first is an audit of all UI and system code on the phone, after V1 step 1. It optimises
every always-running part as far as it goes, not only by assembly: CPU time per frame and idle, wakeups, memory and
GPU time, each measured before and after.

**D130 · 2026-12-20 · Motion sensors: one service, two backends.** The light on glass (D121) follows the phone's tilt.
A small service, `sensors` (own uid, no capabilities, a measured syscall list), reads the accelerometer through the
backend the phone has: the kernel's IIO files, or the maker's sensor HAL, whose legacy module it loads in its own
process (`sensors.<board>.so`, picked as `hw_get_module` does; D116). The vendor's HIDL 2.x / AIDL sensor service is a
later backend for phones without such a module. The service gets the groups of the vendor's sensor service (read from
its rc, D15). It gives out one thing: the light direction on the screen, to the shell's uid alone, only while the
screen is on (the sensor is off otherwise). No app sees raw motion (D90: it reveals typing and place).

**D131 · 2026-12-20 · Quick settings: a glass panel pulled down from the top edge.** Pulled from the status bar over
the home or any app, it follows the finger on a spring and can be caught and pushed back at any point (D122). It holds
what Lumen controls today: Wi-Fi on/off and its network, a brightness slider, dark/light, lock now, time and battery,
and a way into Settings. The system draws it (D49); no app reaches it. Not chosen: a system-info row (health, storage,
developer mode); a minimal set; opening it on the home only.

**D132 · 2026-12-20 · Settings lies on the sky, its rows glass; Light keeps meaning light.** Like the home and quick
settings (D121); the home's cards leave the tree while it is open. Dark look: clear glass rows with white text. Light
look: near-white frosted rows with dark text over the dark sky. What sits on the sky itself (the title, notes) is
white in both. Not chosen: clear glass in both looks (Light would then change apps only); keeping Settings opaque
(cheapest on the GPU).

**D133 · 2026-12-20 · Ready before it shows: the renderer paints ahead a screen past the screen, and the quick panel
waits above it (extends D36).** A layer that comes on with a finger must not be painted in the frame that brings it:
that frame was late at every pull of the quick panel. (1) In frames that have room, after the hidden layers of D36,
the renderer paints every stale layer within one screen of the screen on any side, a list's next rows too. (2) The
quick panel is always in the home's tree, parked above the screen, letting every touch through, not under the lock
screen or the first start (D84). Cost: about 6 MiB of caches for the panel on the reference phone (BENCH.md).

**D134 · 2026-12-20 · Assembly: written in doubt, kept under 2x where it runs for everyone, and bounded by what the
loop itself computes (sharpens D129).** Rather too much assembly than too little. A NEON routine under D129's 2x stays
when it runs in every start or every frame and gives the reference's bytes. Each has the Rust reference, a test on
random and broken input that runs as arm64 in the check, and a BENCH line. The Rust code that decides a row may go to
the assembly proves every load and store with the loop's own arithmetic (a bound from one multiplication is not a
bound on a loop that adds), leaves spare where rounding can differ, treats NaN as outside, and has a test that walks
the loop's own indices. Never for crypto (D16).

**D135 · 2026-12-21 · A phone being debugged stays awake.** It must stay reachable over Wi-Fi with the cable off. Its
screen and backlight still turn off, but it does not suspend and its radio is not set to sleep (D120). Being debugged
means: developer mode is on (D62, until restart; Settings says "The phone stays awake"), or the build is a development
one (a debug phone without a PIN, D118, cannot turn developer mode on). A development shell started with `--sleeps` or
`--wake-after` does sleep (the sleep tests, W2). A phone that ships with developer mode off sleeps as before. Cost:
the battery; on 2026-12-27 the unused, unplugged reference phone was seen to run flat in a couple of days. The
maintainer was offered three ways to sleep sooner and kept it as it is.

**D136 · 2026-12-21 · The name is LumenOS; "Lumen" is its short form.** The repository is `lumenOS`, and where the
project presents itself it says LumenOS (README title, CONTRIBUTING, the picture for links, the phone's About and
welcome screens). Running text, crate names, paths and programs keep "Lumen" (`lumen-init`, `/lumen`): changing those
changes what runs on the phone and gains nothing.

**D137 · 2026-12-21 · A finger's path is evened out where the panel reports it in fits.** Some touch controllers
report a slow finger creeping, then catching up in jumps, so scrolling lags with no late frame. Generic: read from the
reports, no panel is named; nothing is held back on a panel that reports evenly. `lum swipe … fits` imitates such a
panel. How: replaced by D151. Not chosen: a low-pass or speed-adaptive (one-euro) filter (30 to 90 px behind for the
same evenness); a predictor (overshoots a finger that stops).

**D138 · 2026-12-21 · The owner picks a city: it sets the clock's time zone and the sky's sun (completes D128).**
Settings gets a Place page with a built-in, searchable list of cities (name, latitude, longitude, time zone with its
summer-time rule). No network and no location permission; the list and rules are Lumen's own data (D14), today's rules
only (a changed rule comes with an update). Until a city is picked the clock is UTC and the sky keeps its night. Not
chosen: a time zone alone with the sun guessed from it (an hour off at a zone's edges); typed coordinates.

**D139 · 2026-12-21 · The app life cycle (settles D96; AUDIT FL5).** (1) *States.* An app is shown, hidden, frozen or
ended. Left, it is hidden and told "save now"; a few seconds later it is frozen (no CPU, it can watch nothing). Coming
back thaws it at once. When memory runs low the system ends the apps not used for longest; an ended app opens again
from what it saved. (2) *Background work: named system jobs only.* An app asks for a kind of job (finish a transfer,
play sound, an alarm at a time, stay connected for messages). The system runs and limits each; there is no other way
to run unseen. (3) *The open apps.* The switcher is also the task manager: a swipe up from the bottom edge that pauses
shows every open app as a card (its last picture; frozen ones too); a tap goes to it, a card swiped up ends that app,
one control ends all. Each card names the job its app does unseen and lets the owner stop it. Nothing runs that this
screen does not show. (4) *Notices.* An app hands the system a notice (title, text, its icon, what a tap opens); the
owner is asked once per app, at its first one; notices show on the lock screen (text hidden until unlocked) and in a
list pulled from the top. No Lumen server: an app that needs messages from the internet holds a "stay connected" job.
Attacker stopped: an app that works, listens or drains the battery unseen. Not chosen: apps that keep running freely;
ending an app on leave; notices allowed until turned off.

**D140 · 2026-12-27 · Home cards: who shows one, and for how long (completes D123).** An app shows its card by itself:
one per app, always under the name and icon the system knows it by. Swiped sideways it goes, and no new one shows
until that app is opened again. Every card has an end, at most a day ahead; until then it stays, with its app closed
and after a restart. The app sends words, a time to count to or from, and a percentage; the system cuts and cleans the
words, counts and draws. Attacker stopped: an app that poses as another, floods the home, or runs unseen to keep a
card fresh. Not chosen: asking once per app; cards the owner adds from a list; cards that go when their app is closed.

**D141 · 2026-12-27 · An audit after every task.** Before a task's commit, what it changed and touches is gone through
four times: speed (measured on the phone; hot loops in assembly where it gains, D129), code flow, security (as an
attacker, D90), better ways. What is found is fixed or written in AUDIT.md; the task file says what the audit found,
"nothing" included.

**D142 · 2026-12-27 · Over an open app's card the system says who it is.** An app may write its own page title, so its
page no longer proves its name. The switcher draws each app's installed icon and name over its card, out of the app's
reach. Attacker stopped: an app that poses as another. Not chosen: the real name on every page beside the app's title
(noise in every honest app); no own titles.

**D143 · 2026-12-27 · Lumen in the browser, on its own page.** Anyone can use Lumen at lumen.keesog.com: the shell and
its apps as they are, built as WebAssembly and drawn with WebGL 2, never a copy made for the page (the page itself is
a private project). What a browser cannot have (kernel, sandboxes, Wi-Fi, encryption) is made up there and the page
says so. **It is for trying Lumen only, and the phone comes first:** nothing made for the browser is ever in a phone's
program or image, and nothing on the phone is made slower, larger to attack or less strict for its sake. A change to
shared code for it is compared on the phone, before and after (programs and late frames). Not chosen: a film of the
phone; a remake in JavaScript, which would drift from the real one.

**D144 · 2026-12-27 · A maker's drivers get the rights to their own files in /sys.** The `/sys` lines of the maker's
ueventd files (391 of 393 phones have them) are applied at start-up and when a device appears. Not taken: a line that
would let every program write, one for a disk (D115 holds those read-only), and one that is not a device's file.
Attacker stopped: a program with no hardware rights that would drive it through an open file. Not chosen: every line
as Android takes it; none (lights and sensors of other phones may fail when their service runs without root).

**D145 · 2026-12-27 · What a maker's driver keeps across a restart is kept.** Settings named `persist.vendor.*` are
written to Lumen's encrypted data when they change and set again once it is open, before the maker's own set-up for
open data. At most 256, root's file, each set checked against the maker's policy first (D82). No other `persist.*` is
kept. Attacker weighed: a driver that was taken over can leave a bad setting for the next start, in its maker's own
names only. Not chosen: a clean start each time (drivers lose their calibration).

**D146 · 2026-12-27 · The libraries a maker's drivers load come from the phone itself, found by what they say they
are.** Lumen ships none of them and has no list of phones: nothing of Android in Lumen, nothing to keep up per maker.
The linker and libc (the runtime) and the VNDK are taken from the phone's own system partition, only for the drivers'
processes (D63), packed or not, by the name in their manifest; the VNDK from its APEX, else its folders in `/system`.
A vendor that declares none (Android 15 and later) gets its own libraries and the phone's LLNDK list. A missing part
is logged and does not stop the rest. Attacker weighed: a package is trusted as far as the partition it lies on (D29).
Not chosen: a set of these libraries inside Lumen (foreign code to ship and patch for each Android version). For
later, one library at a time: replacements of our own.

**D147 · 2026-12-27 · A name no script declares goes by the vendor's own policy (extends D37).** Most newer drivers
(AIDL, and the vendor's internal services) have no `interface` line: 189 of the 195 corpus phones with such drivers.
Such a name may be registered by a driver whose domain the vendor's SELinux policy lets `add` its type
(`service_contexts`, `vndservice_contexts`), as Android's own manager checks, still only by a process init started, as
its script's user. A name that a script declares stays that service's alone (D37). Attacker weighed: a driver that was
taken over. The one that serves a name keeps it while it runs, so drivers sharing a domain cannot take it (Android
lets it be replaced). Left: such a driver can take a name of its own domain before its owner did, or after it ended.
Not chosen: D37 alone (those drivers do not work).

**D148 · 2026-12-27 · One place for each kind of thing.** `crates/<group>/<part>` holds what runs on the phone, in
seven groups (`system`, `graphics`, `hardware`, `vendor`, `storage`, `proto`, `base`); `vendor` is D78's edge, so the
folder says where Android's names may appear (its parts inside `init` and `sensors` stay there). `apps/<name>` holds
an app whole, `sdk/` what app writers use, `tools/` what never reaches a phone's image. Dependencies are named once,
in the root Cargo.toml. Screenshots stay with the maintainer; the repository has the README's two (`docs/images/`).
The website is a private project of its own (maintainer, 2026-12-27). Not chosen: all crates flat (72 names without
order tell a visitor nothing).

**D149 · 2026-12-27 · The phone's secure world keeps the PIN's key, built without a phone of each kind (amends D61's
last sentence, builds D51 (3), D57).** Our own code where possible, from published sources, tested on the virtual
phone where that can be. (1) `teekey` speaks to the maker's key store (KeyMint, Keymaster 4 and 3); one that says it
is software counts as none (D56). (2) The maker's secure-world daemon runs only when that key store is used. It is
told without a list of names: the service the phone's own policy puts in Android's `tee` domain, or a daemon the
maker's own start-up starts and waits for. (3) Where the daemon's protocol is published (Trusty's storage proxy,
OP-TEE's supplicant) Lumen does its job itself; where not (Qualcomm's `qseecomd`, Samsung's `tzdaemon`) the maker's
runs, with the least it needs (D116). (4) A key is used for data only after it was made, used and used again on that
phone; else the PIN alone keeps it, and the phone says so. Attacker stopped: one with a copy of the storage, guessing
PINs on other machines. Not chosen: waiting for a phone of each kind; rewriting `qseecomd` by guessing at a closed
protocol (a wrong write to the secure storage stays).

**D150 · 2026-12-27 · Data may be lost with the hardware that keeps it; the system may not.** Data that the secure
world or the guess counter no longer gives (bootloader locked or unlocked, older software put back) may become
unreadable, as long as Lumen flashes properly and boots.

**D151 · 2026-12-29 · A panel that reports in fits is followed by the mean of the finger's path (replaces how D137
does it).** D137's filter still felt uneven at ordinary speeds. Such a panel (known from its reports: how much a step
differs from the one before, over the travel, at 125 to 550 units a second) shows the finger averaged over 34 ms
either side of a moment that long and one report before the frame (22 ms until 2026-12-30: too short for stalls of up
to 130 ms), about one of its cycles, so what it holds back and what it catches up with cancel out. Cost: some 25 ms
more behind the finger at 22 ms, 12 ms more at 34 ms. A panel that reports evenly is followed as before, once known.
Let go, content goes on from where it is seen. Not chosen: a line or curve through the reports (overshoots a finger
that stops); on 2026-12-29 also a longer mean (little gained). Found "better", not yet done: AUDIT.md W11.

**D152 · 2026-12-29 · Settings shows every app, and what apps did in the background.** Settings > Apps has two tabs,
Apps and Activity; an app's page has Details and Activity, with the same chart for that app alone. Time on the screen
and in the background are told apart, by hour for 24 hours and by day for seven, with the processor time in each. appd
measures (an app has no say in it) and keeps eight days on the encrypted data partition; nothing leaves the phone.
From an app's page the owner opens, stops or removes it, so the shell may now ask appd to remove an app; installing
stays with the approved bridge (D62). Shown as time, not as a share of the battery: the phone cannot tell which app
drew the current. Attacker stopped: an app that works unseen.

**D153 · 2026-12-29 · Alarms and timers are the first jobs (D139 (2)); an app asks once.** The system keeps the time
and rings, so no app has to run; a Clock app comes with it; silent (screen and vibration) until sound is built. The
first alarm an app sets asks the owner; after that it may, until switched off on the app's page (D152).

**D154 · 2026-12-29 · The first system apps: Clock, Notes, then a reader for the web.** Clock: alarms, timers,
stopwatch, world clock, bedtime (when to wake, how much sleep that leaves, a quiet reminder). Notes: text, checklists,
drawing with a finger, a note locked with the PIN, reminders (the Clock's alarms), folders, pins, search. Sound comes
later. Browser: our own reader first (text, pictures, links, simple forms; no JavaScript, a program from a stranger,
D90); web apps, webmail and video sites do not work in it. A full open-source engine (D14) may follow as its own
decision. Not chosen now: that engine first (large, slow on a cheap phone, patched every few weeks).

**D155 · 2026-12-29 · Notes opens on its list; a locked note is part of it.** A locked note keeps its place as a
frosted card with "Locked note" and its date: no title, no words, not found by search. A tap brings the system's own
PIN pad (the app never sees the PIN); one PIN opens one note, out of its card. It locks again when it is left, the app
goes out of sight or the screen turns off. What it holds is encrypted, not only hidden. With the PIN lost the note is
lost too, and Notes says so once, before the first one is locked. Attacker stopped (D90): someone with the unlocked
phone in hand, or a copy of the app's folder. Not chosen: one locked folder; one PIN for all; hidden without
encryption.
Built 2026-12-30: the key is made from the disk key and the app's id, so it needs the PIN each time and nothing more is
stored; every app gets it through the SDK (tasks/N1.md).

**D156 · 2026-12-30 · One screen flows into the next, everywhere.** For all UI elements where possible, with no work
by the app. When a build of the screen takes views away and brings others, the toolkit pairs cards with cards like
them, in page order and over the shortest way, and their words with the words of the other. A pair moves, grows and
changes colour from where it is seen; words that differ turn into each other in place, in the same frame. Not paired:
whole pages, what opens out of a place (D122), rows of a list that lost or gained some, and what would have to fly
far. In the SDK the same `morph` id on two views says which becomes which; `apart` keeps a view out. Glass on its way
shows only what is under all glass, and glass shows what its own box lies on, not what is beside it (the frames have
no time for more).

**D157 · 2027-01-01 · The internet for apps: a service fetches, apps never hold a socket.** A small program of Lumen's
looks up names, speaks TLS and checks certificates; an app asks for a web address and gets the answer. An app names the
sites it needs in its manifest and the owner is asked once (off again on its page in Settings); only an app that says it
is a browser may ask for any site, and the question says so. TLS is rustls with its certificate checker, pinned, TLS 1.3
only, on `crypto`'s ciphers (libcrux, HACL*), X25519 with ML-KEM-768 first. This widens D14/D16's exception to rustls,
webpki, what they need, and Mozilla's list of authorities. Attackers stopped (D90): someone on the network; a taken-over
app that would look around the home network, leave out the encryption or hide whom it talks to. Not chosen: sockets for
apps; our own TLS (new code for certificates, facing everyone).

**D158 · 2027-01-01 · The browser: pages look like the site; scripts only where the owner says so (changes D154).** Our
own engine reads HTML and CSS and lays a page out as its maker meant. JavaScript is off until the owner allows that
site, asked per site. Allowed, a site may also keep cookies and storage, so that a sign-in lasts; elsewhere they go with
the tab. Scripts of other companies on the page stay blocked unless they are allowed too. What must work on an allowed
site: browser games and videos. Allowed sites are
shown by WPE WebKit (open source, D14; an exception to D2), each in a locked process of its own, after our own engine;
first it is tried on the phone: memory, a game, a video. Attacker stopped (D90): a page that attacks through scripts
meets them only on sites the owner trusts. Not chosen: every page in Lumen's own look; every script of an allowed page;
Boa (no games or video); Servo (no video sites yet); WebKit for every site.
