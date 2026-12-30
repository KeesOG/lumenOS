# Apps

Each app has everything in its own folder: `manifest` (name, id, what it may do), `icon`, and its code.
`cargo xtask app <name>` packs one into a `.lum` file. To write your own, start from [hello](hello) (Rust) or
[counter](counter) (C); [the SDK](../sdk) has the rest, with a larger example in
[parts.rs](../sdk/lumenapp/examples/parts.rs).

| App | What it is |
|---|---|
| [calculator](calculator) | Calculator |
| [clock](clock) | Alarms, world clock, timers and a stopwatch; the system rings |
| [notes](notes) | Notes with checklists, folders, reminders, search and a lock |
| [phone](phone) | Phone; calls come later |
| [messages](messages) | Messages; texts come later |
| [reader](reader) | Shows a text file you hand it |
| [bounce](bounce) | A small game that draws its own picture |
| [hello](hello) | The smallest app, in Rust |
| [counter](counter) | The smallest app, in C |
