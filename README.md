<h1 align="center">LumenOS</h1>

<p align="center">
  <b>A new phone system: beautiful, private and fast, also on cheap phones.</b><br>
  Not Android and not iOS. Written from scratch.
</p>

<p align="center">
  <img src="docs/images/hero.png" width="860" alt="LumenOS on the test phone: home screen, Calculator, quick settings and the Phone app">
</p>

<p align="center">
  <b><a href="https://lumen.keesog.com">Use it in your browser</a></b> ·
  <b><a href="https://lumen.keesog.com/code.html">See how it all connects</a></b> ·
  <a href="#what-works-today">What works</a> ·
  <a href="#try-it">Try it</a> ·
  <a href="#questions">Questions</a>
</p>

> [!IMPORTANT]
> **Lumen is early.** It runs on one test phone, cannot make calls yet, and cannot be installed on other phones yet.

## What makes it different

- **It feels alive.** The background follows the real sun in your city. Buttons and panels look like thick, clear glass:
  tilt the phone and the light slides along their edges.
- **It is yours.** No account, no tracking, no ads.
- **It is built to be safe.** Every app is locked in its own box and only gets the file you hand it. Your data is
  encrypted. There is little code to attack, now that AI finds bugs faster than people can fix them.
- **It is fast on cheap phones.** Lumen is written in Rust, a language that rules out many common security bugs. The parts
  where every millisecond counts, such as drawing letters, icons and the start-up light, are hand-written in assembly, the
  processor's own language.
- **It is meant to last.** The goal is one system for phones of every maker, also after the maker stops updating them.

<p align="center">
  <img src="docs/images/parts.png" width="860" alt="An example notes app: a sheet, a menu on a held note, a list under glass bars; and the open apps">
</p>

## What works today

| Works on the test phone | Still to come |
|---|---|
| Home screen, app library and search | Calls, SMS and mobile data |
| Lock screen with PIN, encrypted storage | Sound and camera |
| Wi-Fi, battery, sleep and wake | Bluetooth |
| Quick settings, Settings, light and dark look | Notifications |
| Switching between apps, app cards on the home screen | Locked notes, drawing in notes |
| Notes with lists, folders, search and reminders | A simple web reader |
| Clock: alarms, timers, stopwatch, other cities | An app store |
| A keyboard with copy and paste in every app | |
| Calculator, a text reader and a small game | |

## Try it

**[In your browser](https://lumen.keesog.com):** the real screen and apps, on a PC or a phone, nothing to install. What lies
under the screen, such as Wi-Fi and encryption, is made up there.

**From the source,** in a window on Linux. You need [Rust](https://rustup.rs).

```sh
git clone https://github.com/KeesOG/lumenOS && cd lumenOS
./setup.sh           # says what is missing on your PC
cargo xtask home     # click and drag as a finger would
```

## Questions

**Will it work on my phone?** That is the goal for every 64-bit phone whose maker lets you unlock it. Today it runs on
one. You can [check your model](docs/PHONES.md) without touching your phone.

**Do Android apps run?** No, on purpose: they would bring Android's weak spots along. Lumen has its own apps, and
[anyone can write one](sdk/lumenapp/examples/parts.rs).

**Who makes it?** Most of the code is written by AI under [strict rules](CLAUDE.md), and the design choices are a person's.
The [security audit](docs/AUDIT.md) is public, open problems included.

**Can I help?** Yes: [ask or share an idea](https://github.com/KeesOG/lumenOS/discussions), [help build it](CONTRIBUTING.md) or
[report a security problem](SECURITY.md). Curious how it works? Read [the design](docs/DESIGN.md) and
[the roadmap](docs/ROADMAP.md).

Free to use under the MIT or Apache 2.0 licence, your choice.
