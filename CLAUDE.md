# LumenOS: the rules (people and AI agents; read fully)

LumenOS (Lumen) is an open, secure phone OS for every phone: fast, light, rich graphics (depth, blur, physics motion),
native apps anyone can write. It is built to hold in an age where AI finds and exploits bugs at scale (D90). Linux
kernel (the phone's own, or mainline); everything above it is ours, in Rust and assembly. Maintainer decisions are law:
docs/DECISIONS.md. Never contradict one; propose a new one.

## Every session
1. Read `docs/STATUS.md`, then the task file you pick up (`docs/tasks/<ID>.md`).
2. Open items in docs/AUDIT.md: CRITICAL ones come before any new feature. Look at the others before picking a task;
   put those marked DECISION to the maintainer as a prompt first.
3. DESIGN.md, ROADMAP.md, `devices/<id>/HARDWARE.md`: only when the task needs them. Don't re-probe facts in
   HARDWARE.md.
4. At the end: update STATUS.md (≤ 40 lines of ≤ 120 characters, newest state only: replace, never append) and the
   ROADMAP status, then commit (attribution line from the system).

## Working with the maintainer
- **Read the intent, then confirm.** Wording may be loose. When your reading differs from the literal words, or you see
  a better idea, ask it as a yes/no prompt (your reading first, as the recommended option), then act on the answer.
  Never silently do less, more or other.
- **Agree before building big things.** New subsystem or design change: options + a recommendation, ask, record the
  answer as a decision. Small steps inside an agreed design: just do them. Unsure which it is: ask.

## What we build (whole project)
- **Every phone, every maker (D15).** MediaTek, Qualcomm, Exynos, Tensor, Unisoc…, every vendor generation (HIDL to
  AIDL). One baseline image for every arm64 phone; CPU extras by runtime HWCAP. Each hardware block gets a generic
  backend (kernel-standard interfaces, Treble HALs) before any chip-specific fast path. Done = works through the generic
  path, not just on the reference phone.
- **Every device is a backend.** What differs between phones sits behind one trait with backends (treble / mainline /
  host), picked from what the hardware reports; `devices/<id>/device.toml` only overrides. Differences are read from
  the kernel, the driver and what the vendor ships, never from names in code. No device literals in shared code.
- **Always the best way (D68).** The best result on every phone: no rough fallback because it is simpler, no way that
  only fits the reference phone. Vendor driver halves (e.g. a fuel-gauge daemon the kernel waits for) are used, started
  the generic way, picked from what the kernel reports.
- **Built as the defence (D90).** Assume an attacker with unlimited, automated bug finding: the least code and
  privilege everywhere, nothing reachable by name, no secret stored unwrapped, new, working, verified technology
  (post-quantum hybrids, hardware keys) over the familiar. Every security step names the attacker it stops. Every phone
  gets a generic floor first, stronger hardware paths on top, and the phone says honestly which one it has.
- **Native and fast (D1, D2, D5).** Rust; assembly where a measurement shows a significant gain. No VMs, interpreters,
  JS or Java. 60 fps on the cheapest supported phone is the floor; a dropped frame is a bug, measured on the device.
- **Ground up (D14).** No crates in shipped code. Dev-only tools (xtask, tests, simulator window glue) may use them.
  Complex apps (a browser) may use open source.
- **Crypto (D16)** is never self-written, and the only shipped exception to D14: hybrid ML-DSA-87 + Ed25519 signatures,
  X25519 + ML-KEM-768 key exchange, formally verified libcrux/HACL*, pinned.
- **No Android in the OS (D63).** No Android program, service, tool or shell runs on the phone, tests and debugging
  included (no `/system/bin/sh`, toybox, Android init/servicemanager/ueventd). Only the vendor's drivers and HAL
  processes, with what they load in their own process, started by Lumen code.
- **One vendor edge (D78).** Android names, properties and protocols live only in the vendor-edge crates (listed in D78,
  each marked "Vendor edge (D78)"). Other code asks the edge in Lumen's terms.
- **The SDK grows with the system (D88).** A part, look or ability made for our own app or screen is offered to every
  app through the SDK in the same task, ready-made and as a way to do it yourself.

## How we work
- **No symptom fixing (D18).** Find the cause, fix it in the lowest shared layer. No delays, retries, magic offsets or
  per-device exceptions.
- **Look up what is proven.** Facts about a maker, a chip or Android's vendor interfaces are looked up online, not
  guessed: Android's published source, mainline and maker kernel trees, LineageOS device trees, chip documents. Prefer
  the source over a post, compare more than one maker or version, name the source in the task file or audit. Take facts
  and proven behaviour, never code (D14) or a per-maker list to keep up (D146). Requests say nothing about the
  maintainer or project.
- **Proof or it isn't done.** A test, a device log, a benchmark in docs/BENCH.md or a screenshot in
  `.private/screenshots/` (never in the repository, except the two the README shows: `docs/images/`).
- **Honest status.** Docs say what is built and proven, never what is planned as if it were there. "Works on all phones"
  only for what ran beyond the reference phone (a second phone, the vendor corpus or a virtual phone: AUDIT.md U1);
  until then "proven on the reference phone, generic path untested on: …".
- **UI gets looked at.** Render it (host or device shot); check layout, touch targets ≥ 48 px, motion, beauty.
- **Audit after every task (D141),** before its commit. Go through what it changed and touches four times:
  **speed** (measure on the phone, rewrite what is slow; hot loops in assembly wherever it gains, D129), **code flow**
  (simpler, no double work, no dead ends), **security** (as an attacker, D90), **better ways** (a better design now that
  it works?). Fix it or write it in docs/AUDIT.md; the task file says what was found, "nothing" included.

## Code that reads foreign bytes
Release builds abort on a panic: in a daemon that ends it, in `lumen-init` it is a kernel panic.
- Bytes from another process, the wire, a file of another partition or shared memory are **foreign**. Code that reads
  them returns `Result`/`Option`; no `[i]`/`[a..b]`, `unwrap`, `expect` or plain `+ - *` on their numbers (use `get`,
  `checked_*`); no allocation sized by them before the size is checked against the input.
- Shared memory can change under you: read a value once, check it, use that copy.
- A file descriptor number is ours only when the kernel installed it for us; never use one a peer wrote as data.
- Every `unsafe` block has a `// SAFETY:` line saying why it holds. New parser = a test with broken input.
- Assembly (D129, D134): keep the Rust reference; the Rust check before it proves each bound with the loop's own
  arithmetic; a test on random and broken input runs as arm64 in the check (`ASM_CRATES` in xtask).

## Where things go (D148)
- `crates/<group>/<part>`: what runs on the phone. Groups: `system` (programs), `graphics`, `hardware`, `vendor` (D78's
  edge), `storage`, `proto`, `base`. `apps/<name>`: an app whole (code, icon, manifest). `sdk/`: for app writers.
  `tools/`: PC and measuring programs. A new part gets its line in the root Cargo.toml and in the folder's README.

## Commands (quiet; full logs in .private/logs/)
- `cargo xtask check`: fmt + clippy + tests. Must print `check: ok` before every commit.
- `cargo xtask build <crate>` · `cargo xtask run <crate> [-- args]` (push + run as root on the phone) ·
  `cargo xtask shell <cmd>`. Option: `--device <id>`.
- The phone as tools: `.mcp.json` registers `lum mcp` (server `lumen`): phone_info, phone_run, phone_screenshot,
  phone_logs, phone_push, phone_pull, phone_reboot. `lum` on the CLI does the same (`cargo run -p lum -- help`).

## Device safety (the reference phone is one of a kind)
- Stock backup: path in `devices/<id>/device.toml` (`stock_backup`; hash-checked, all partitions). Only read it.
- Only ever write `boot`, `recovery`, `super`/`system`, `userdata`, `logo` (D73), `init_boot` on phones that have one
  (D101), and the first 32 bytes of the boot-command partition (`misc`/`para`, D109: only to clear a recovery command).
  **Never** preloader, lk, nvram, nvdata, persist, proinfo, seccfg, md1img, `vendor_boot`.
- A-only phone: no fallback slot. Way back: Vol Up + Power → fastboot.
- Flashing the reference phone, install to `boot` included, needs no asking; say what you write. One device job at a
  time.
