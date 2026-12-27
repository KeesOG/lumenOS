# Apps

Each app has everything in its own folder: `manifest` (name, id, what it may do), `icon`, and its code.
`cargo xtask app <name>` packs one into a `.lum` file. To write your own, start from [hello](hello) (Rust) or
[counter](counter) (C); [the SDK](../sdk) has the rest, with a larger example in
[parts.rs](../sdk/lumenapp/examples/parts.rs).
