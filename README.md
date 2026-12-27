<h1 align="center">LumenOS</h1>

<p align="center">
  <b>A new phone system: beautiful, private and fast, also on cheap phones.</b><br>
  Not Android and not iOS. Written from scratch, for every phone.
</p>

<p align="center">
  <img src="docs/screenshots/hero.png" width="860" alt="LumenOS on the test phone: home screen, Calculator, quick settings and the Phone app">
</p>

<p align="center"><b><a href="https://lumen.keesog.com">lumen.keesog.com</a></b></p>

<p align="center">
  <a href="#why-lumen">Why Lumen</a> ·
  <a href="#what-works-today">What works</a> ·
  <a href="#try-it-on-your-pc">Try it</a> ·
  <a href="#questions">Questions</a> ·
  <a href="#join-in">Join in</a>
</p>

> [!IMPORTANT]
> **Lumen is early.** It runs on one test phone. It cannot make calls yet, so it is not ready for daily use, and it
> cannot be installed on other phones yet.

## Why Lumen

- **Yours.** No account, no tracking, no ads.
- **Alive.** The background is a sky that follows the real sun in your city. Buttons and panels are glass, lit by one
  light that moves as you tilt the phone. What you tap opens into what you see next.
- **Safe in the age of AI.** AI now finds software bugs faster than people can fix them. So Lumen is small, every app is
  locked in its own box, and an app only gets the file you hand it. Your data is encrypted behind your PIN.
- **Fast on cheap phones.** It is built and measured on a low-cost phone, and has to move smoothly there.
- **No forced goodbye.** The goal is one system for phones of every maker, also after the maker stops updating them.

<p align="center">
  <img src="docs/screenshots/parts.png" width="860" alt="An example notes app: a sheet, a menu on a held note, a list under glass bars; and the open apps">
</p>

## What works today

| Works on the test phone | Still to come |
|---|---|
| Home screen, app library and search | Calls, SMS and mobile data |
| Lock screen with PIN, encrypted storage | Sound and camera |
| Wi-Fi, battery, sleep and wake | Bluetooth |
| Quick settings, Settings, light and dark look | Notifications |
| Switching between open apps, cards from apps on the home screen | An app store |
| 7 small apps, among them Calculator, Reader and a game | Typing inside apps |

## Try it on your PC

You can use the home screen in a window on Linux, no phone needed. You need [Rust](https://rustup.rs).

```sh
git clone https://github.com/KeesOG/lumenOS && cd lumenOS
./setup.sh           # says what is missing on your PC
cargo xtask home     # click and drag as a finger would
```

## Questions

**Will it work on my phone?** That is the goal for every 64-bit phone whose maker lets you unlock it. Today it runs on
one. Lumen's phone check has read the software of 15 phones from 9 makers on a PC, without starting on them. You can
[check your model](docs/PHONES.md) too, without touching your phone.

**Do Android apps run?** No, on purpose: they would bring Android's weak spots along. Lumen has its own apps.

**Who makes it?** Most of the code is written by AI, under [strict rules](CLAUDE.md), and the design choices are a
person's. Nothing counts as done without a test, a measurement or a picture that proves it. The
[security audit](docs/AUDIT.md) is public, open problems included.

## Join in

| You want to | Start here |
|---|---|
| Ask something or share an idea | [Discussions](https://github.com/KeesOG/lumenOS/discussions) |
| Check your phone's model | [docs/PHONES.md](docs/PHONES.md) |
| Write an app, in Rust or C | [An example app](crates/lumenapp/examples/parts.rs) and [the C header](sdk/include/lumen/lumen.h) |
| Help build it, also with an AI assistant | [CONTRIBUTING.md](CONTRIBUTING.md) |
| Report a security problem | [SECURITY.md](SECURITY.md) |
| Know how it works and what comes next | [The design](docs/DESIGN.md) · [the roadmap](docs/ROADMAP.md) · [measurements](docs/BENCH.md) |

Free to use under the MIT or Apache 2.0 licence, your choice.
