# Security

Lumen is built to hold against an attacker with unlimited, automated bug finding. Reports are welcome and
taken seriously.

## Reporting a problem

Please report in private first: on GitHub open the repository's **Security** tab and choose **Report a
vulnerability**. Do not open a public issue for something that can be used against a phone.

Say what you found, where (file or program), and how to trigger it. A test that fails is the best report.

## What counts

- A sandboxed app reaching a file, device, process or network it was not handed.
- Anything that reads the user's data without the PIN, or learns the PIN faster than the guess limit allows.
- A crash or wrong behaviour of a system program caused by data from an app, a file of another partition, the
  USB link or the network.
- An unsigned or changed image, app or update being accepted.
- A way for a card or USB disk to stand in for the phone's own storage.

## What to know

- Lumen is early: [docs/AUDIT.md](docs/AUDIT.md) lists the open findings we already know of. A report that
  matches one is still useful if it adds a way to trigger it.
- Developer builds carry an open USB link by design; release builds do not. Report against release behaviour.
- The phone maker's own drivers and firmware are outside what Lumen can fix, but tell us: Lumen can often
  narrow who may reach them.

## What stands in the way of an attack

| Attack | What stands in the way |
|---|---|
| A hostile app | Its own user, its own empty view of the file system, a short list of allowed kernel calls. It can open nothing by name: a file or photo is handed to it one item at a time, by you. |
| A changed app or system image | Hybrid signatures (post-quantum ML-DSA-87 plus Ed25519). Apps are checked block by block while they run. |
| A stolen phone | Storage encrypted with AES-256. The key needs your PIN *and* a key inside the chip, so guessing happens on that phone, at the chip's pace, with a limit. |
| Hostile data from a file, the USB cable or the network | Code that reads outside data must not crash on it: no unchecked indexing or arithmetic, enforced by the build, each reader tested with broken input. |
| A bug in one of the maker's closed helper programs | Fewer of them run at all, each with no more rights than its own file grants. The kernel refuses writes to 35 of the reference phone's 37 partitions. |
| Bugs in cryptography | No self-written cryptography: formally verified libraries, pinned. |

**Known limits, said plainly.** The audit is public, open findings included: [docs/AUDIT.md](docs/AUDIT.md). The
reference phone's chip has a public boot-ROM weakness, so on that phone a long PIN is the real protection against
someone holding it. Phones without a usable hardware key get a software-only PIN guard, and the phone says which
protection it has. The partition lock and the replaced helper programs are proven on the reference phone only.
The maker's drivers are closed code that Lumen can fence in but not fix.
