# The design of Lumen

The design as one story. A number in brackets (D15) points at the decision in [DECISIONS.md](DECISIONS.md), with its
reasons and alternatives. Parts that are agreed but not built say so; the exact state is in [STATUS.md](STATUS.md).

## 1. Goal

An open, secure phone OS for every phone: fast, light, good to look at, with native apps anyone can write (D1, D6, D8).
Open source under MIT or Apache 2.0 (D25). Four rules shape everything else:

- **Built as the defence (D90).** Assume an attacker who finds bugs by machine, at scale. So: the least code and
  privilege everywhere, nothing reachable by name, no secret stored unprotected, new and verified technology where it
  works. A protection counts only when every phone has at least a generic floor of it.
- **Every phone, every maker (D15, D68, D99).** One system image for all 64-bit ARM phones. Differences are read from
  what the phone reports or its maker shipped, never from a model name in code. The target is at least every phone
  LineageOS supports.
- **Ground up (D14, D63).** No third-party code in what runs on the phone, except cryptography, which is never
  self-written (D16). No Android program runs on the phone.
- **Find causes (D18).** No delays, retries, magic numbers or per-phone exceptions to make a symptom go away.

## 2. The layers

```
  Apps                native programs in a sandbox, shipped as signed .lum files
  ──────────────────────────────────────────────────────────────────────────────────────────────
  shell               compositor and renderer, system screens, keyboard
  services            appd (apps), wifid (Wi-Fi), power; later sound, telephony, updates
  lumen-init          first process: storage, encryption, PIN, service table, vendor start-up
  ──────────────────────────────────────────────────────────────────────────────────────────────
  vendor edge         the only code that knows Android's formats and protocols (D78)
  hardware backends   what differs between phones sits behind a trait, picked from what the phone reports
  ──────────────────────────────────────────────────────────────────────────────────────────────
  the maker's drivers and their helper processes · the phone's own Linux kernel
```

**Languages (D2, D5).** Rust, with assembly only where a measurement shows a significant gain. No virtual machines,
interpreters or managed runtimes, in the system or the SDK. Apps reach the system through a plain C interface, so any
low-level language can be used.

**Backends today.** Display, input and the key guard are traits with several backends. Battery, power and Wi-Fi read the
kernel's generic interface directly, which serves every phone. A backend for mainline kernels does not exist yet.

**Repository (D148).** `crates/`: what runs on the phone, one crate per job with its own tests. `apps/`: each app whole.
`sdk/`: for app writers. `tools/` and `xtask/`: PC programs, build and test. `devices/<id>/`: what is known about a
phone.

## 3. Running on every phone

**The kernel and the drivers stay (D4).** They are the maker's; Lumen replaces everything above them.

**Generic first (D15).** Every hardware block has a backend that works on any phone, through kernel-standard interfaces
(DRM/KMS or fbdev, evdev, ALSA, power_supply) or the standard hardware services every Android phone must offer. A
chip-specific path may stand beside it as a fast path, never as the only way. The build targets the plain ARMv8.0
baseline; faster CPU features are picked at run time.

**Always the best way (D68).** Where hardware needs the maker's own helper program to work at its best (such as a
fuel-gauge daemon the kernel waits for), Lumen starts that helper as the maker's scripts describe, picked from what the
kernel reports.

**The vendor edge (D78).** Lumen's own code never uses Android's names, properties or protocols. A small set of crates
translates: binder and the service managers, the display service client, the readers for the maker's start-up scripts,
device rules, service lists and security policy, the property store, and the loader for the maker's GPU driver.

**Starting the maker's side (D37, D39, D46, D76, D77, D79, D80, D82).** Init runs the hardware set-up steps of the
maker's scripts and starts its hardware services on demand, each with the user and rights its own script names. A
service may register only the names its script declares. Init keeps the property store those processes expect; the
maker's own security policy decides who may set which property. Calibration partitions are mounted read-only and never
written.

**Display (D17).** One `Display` trait with three backends, picked from what the hardware reports: fbdev (old kernels),
Android's standard display service, and KMS (newer and mainline kernels). *State: the first two are built. KMS is built
for init's own screens (splash, PIN) and proven on the virtual phone; the shell's GPU renderer on KMS is not built.*

**Proof without owning every phone (D91, D99).** The firmware check runs every vendor-edge reader over the real firmware
of many phones, kept outside the repository, and builds Lumen's boot image for each. The same image starts in a virtual
phone on Google's generic kernel. Real phones, one per chip family, prove the drivers. "Works on all phones" is only
said for what ran beyond the reference phone.

## 4. Start-up and services

**Init (D39, D44).** `lumen-init` is the first process. It runs Lumen's services from a typed table in its code
(program, user, rights, restart rule, what must be ready first), on one event loop. A service that ends is restarted
with the reason logged; a crash loop stops and is reported.

**Every program has its own user and limits (D38, D45, D83).** Only the capabilities it needs, and an allow-list of
kernel calls taken from a measured run. Any other call ends the program and is logged. The app sandbox uses the same
mechanism.

**Boot images (D4, D20, D101).** Lumen's ramdisk goes into the phone's own boot image format, keeping the phone's
kernel; on newer phones it lives in `init_boot`. Test images go to `recovery` first; the real install goes to `boot`.

**What may be written (D73, D101).** Only `boot`, `init_boot`, `recovery`, `super`/`system`, `userdata` and `logo`, plus
the 32 bytes that clear a recovery command (D109). The bootloader, the radio's calibration data and the phone's identity
partitions are never touched.

**Power (D28, D67, D70, D71, D72).** Battery state comes from the kernel's standard class. The screen dims and sleeps;
the phone suspends and wakes on the power key, charger or an alarm. Power-off stops services and unmounts storage
cleanly. Plugged in while off, the phone shows a charging screen without starting the full system. The compositor drives
CPU and GPU clocks: up on touch and during motion, down when idle.

## 5. Graphics and the look

**Look (D6, D74, D75, D121–D128, D156).** "Living light", an identity built on depth and motion: glass that bends what
lies behind it, highlights that follow the phone's tilt, one light and shadow model for the system and every app; one
continuous space instead of separate screens, where one screen flows into the next, across apps too; living type;
haptics and sound from the same tokens as motion; colour that follows the real sun. Dark by default. The boot mark is
drawn in code, sharp at every resolution. The floor is 60 frames per second on the cheapest supported phone; a late
frame is a bug, measured on the device. *State: most of it runs on the reference phone (tasks/V1.md); sound is not
built.*

**Renderer (D30, D34, D35, D36, D43).** A retained scene: costly content (backgrounds, blur, text, card faces) is drawn
into cached textures only when it changes; each frame composes the cached layers at their animated positions. A fading
subtree is composed as one group. Layers not on screen yet are painted ahead within a per-frame budget. OpenGL ES 3.0 is
the baseline, behind a trait.

**Text (D31, D127).** Lumen's own glyph rasteriser fills an atlas on the CPU; the GPU only composes. Inter is the UI
font. *State: simple scripts only; a full shaper is a later step.*

**Toolkit (D32).** Declarative: a screen is a function from state to a tree of views, laid out with rows, columns and
stacks. Changes animate by themselves, with springs run by the compositor.

**Style (D110).** One style for the whole system, as data (`crates/graphics/style`): tokens for colour roles, type
scale, spacing, radii, elevation and springs, and the user's choices (dark or light, accent, contrast, text size,
roundness, motion). Colours are made from two tints through OKLCH, with every text pair at its WCAG contrast by
construction. A theme file (Lumen's own line format, read strictly) changes parts; a colour that breaks a pair is
refused. What lies on the wallpaper uses the dark style's glass roles. *State: the shell, init's PIN screen and apps
draw from it; the user's choices are not kept over a restart yet (tasks/K1.md).*

**Input (D27, D151).** The compositor reads input from the kernel's event devices. Injected test input goes through
virtual kernel devices, so it takes the same path as a finger.

**Modes (D23).** One switch between Beautiful (the full look), Minimal (few animations, cheapest drawing) and Ultra
secure (deny by default: network allow-lists per app, no USB data, sensors only for allowed apps). *State: planned.*

## 6. Apps

**Native and sandboxed (D1, D7, D10).** An app is a native program in its own process, with its own user, its own empty
view of the file system and an allow-list of kernel calls. Android apps are not supported, on purpose.

**Nothing by name (D40, D64).** An app talks to the system over one socket and can open nothing itself. What it may use
is handed to it: its own data folder at start, a file or photo when the user picks one in a system picker, and camera,
microphone and location after one remembered system prompt. Every grant is logged in one place. Both ends of the
protocol are generated from one schema, and generated code checks every length (D49).

**Secrets (D155).** An app can seal what it keeps so that it opens only after the owner's PIN. The system's own pad
asks; the app gets a key that is its alone, never the PIN. *State: built; the PIN path is proven on the virtual phone.*

**Two ways to draw, which mix (D9, D49, D65, D66, D88, D89).** By default an app describes its screen as a tree and then
sends only changes; the system lays out, draws and animates it, so a slow app never drops a frame. An app that wants its
own pixels gets a surface: shared buffers shown with no copying. The SDK offers every part ready-made and as a way to do
it yourself.

**Life cycle (D139, D140, D152, D153).** An app out of sight is frozen after a few seconds and stays open. The system
keeps the time for alarms and timers, so no app has to run for them. Settings shows what every app holds and did in the
background. *State: other background jobs and notifications are not built.*

**The app file (D13, D50, D54, D86, D95).** A `.lum` file holds a read-only file-system image, its hash tree and a
signed footer. The kernel checks every block as it is read. Before mounting, Lumen proves the image has exactly the
plain shape its own formatter writes. The developer's key signs the app; the first install pins that key, and an update
must carry it. An app may ship a small vector icon.

**The SDK (D49, D89, D125).** A C header as the stable base, a thin Rust SDK on top, and live reload.

## 7. Security

**Cryptography (D16, D19).** Formally verified libraries, pinned. Signatures are hybrid, post-quantum ML-DSA-87 plus
Ed25519, and both must hold. Key exchange is X25519 plus ML-KEM-768. Every format carries an algorithm identifier, so
algorithms can be replaced without a format change.

**Against a quantum computer (checked 2026-12-19).** Such a computer breaks public-key schemes built on factoring or
elliptic curves (RSA, ECDSA, X25519 alone); it only halves the strength of symmetric ciphers and hashes.
- *Data at rest* is symmetric only: AES-256-XTS for the data, ChaCha20-Poly1305 (256-bit key) for the wrapped disk key,
  Argon2id and HKDF-SHA-256 to derive it. 256-bit keys keep 128 bits.
- *Signatures* (system image, ramdisk, apps): a broken Ed25519 alone forges nothing.
- *Vendor partitions* are opened by hash-tree roots (SHA-256) pinned in Lumen's signed ramdisk; the vendor's own RSA
  signature is not what Lumen trusts.
- *Not Lumen's and not post-quantum*: the bootloader's check of what it starts (the maker's RSA, off on an unlocked
  phone), and Wi-Fi's handshake (WPA2/WPA3, set by the standard and the access point).
- *Not built yet*: key exchange. No Lumen protocol encrypts over a network today; the first that does must use the
  hybrid.
- *The weak link is not quantum* but a short PIN. Argon2id slows its guesses, and the phone's hardware key binds them to
  the phone where one answers.

**Your data (D50 to D53, D56 to D61, D149).** Encrypted with AES-256-XTS by the kernel, after a self-test proves that
the kernel really writes standard ciphertext under Lumen's key. The PIN together with a key that cannot leave the
phone's hardware wraps the disk key, so guessing has to happen on that phone. Where the hardware limits guesses itself,
that limit is used; otherwise Lumen counts wrong PINs, slows down, and erases the key after too many. A phone with no
hardware key gets a software-only guard and says so. The PIN screen tells how long the chosen PIN holds.

**The PIN path (D59, D84, D87).** At boot, init draws the PIN screen before any other process runs. After boot the lock
screen takes the digits and hands them once to init, which checks them with the same guard.

**Verified system (D29, D41, D47, D48).** The maker's partitions are mapped through the kernel's block checker with the
values read from the phone at install. System images are signed, and the installer refuses an unsigned one. *State:
built for the reference phone. Agreed and not built: Lumen's own boot key with a relocked bootloader where the phone
accepts one (D93), confining the maker's code with its own security policy (D92), a signed updater on the phone (D94).*

**Try mode (D102).** Started once from memory by the installer, Lumen is a guest on a phone that holds another system
and its owner's data. The installer puts a settings file in front of the signed ramdisk; init takes from it only what
makes a start more careful. Every storage device is made read-only in the kernel the moment its node exists, the data
partition is never opened (without Lumen's header it would be formatted at the first PIN), /data is memory, the restart
flag is left alone, and a time limit, shown on screen, restarts the phone. This stops the mistake of erasing someone's
phone by trying Lumen; it does not stop a maker's program that talks to the storage chip directly. *State: built; proven
on the virtual phone and the reference phone.*

**Developer access (D22, D42, D55, D62).** The developer link `lum` is open only in developer builds. A release phone
has it off; turning it on needs the PIN, lasts until the next restart, and each computer must be approved on the phone
and prove its key.

**Security dashboard (D23, D111).** A plain-language screen: what went in and out, who used which sensor, what was
blocked, which protection this phone has. *State: the first part is built (tasks/H1.md): Settings, Phone health shows
every protection as on, weak, missing or not known, from a report lumen-init makes. Network and sensor use is not
recorded yet.*

## 8. Developer tools

**`lum` (D22, D24, D26).** One tool on the computer, one small service on the phone, an own protocol over USB or Wi-Fi
([LUMBRIDGE.md](LUMBRIDGE.md)): run, push, pull, logs, screenshots, taps, flashing, live reload of apps, and the same as
tools for AI agents. *Planned: inspectors, a debugger bridge.*

**`xtask`.** `check` (format, lints, tests), `image`, `install`, `app`, `virt` (the virtual phone), `phone` (check a
phone's firmware). The firmware check over every phone: `cargo run -p corpus`.

How the project works, and the rules for code, are in [CLAUDE.md](../CLAUDE.md).
