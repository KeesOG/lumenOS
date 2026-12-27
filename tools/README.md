# Tools

Programs for the PC, and programs that measure a phone. None of them is part of what a phone gets.
Build commands are in `xtask` (`cargo xtask` lists them).

| Tool | What it does |
|---|---|
| [lum](lum) | Talks to a phone that runs Lumen: files, logs, screenshots, apps |
| [installer](installer) | Puts Lumen on a phone, and back |
| [corpus](corpus) | Reads the firmware of many phones and says what Lumen would get wrong |
| [sim](sim) | The home screen in a window on the PC |
| [probe](probe) | Asks a phone what its hardware is |
| [stylesheet](stylesheet) | Draws the whole style as one picture |
| [cpuprof](cpuprof) | Shows where a phone's processor time goes |
| [systrace](systrace) | Shows which kernel calls a program makes |
| [speedbench](speedbench) | Times the heavy parts of Lumen on a phone |
| [scenebench](scenebench) | Times the renderer's bookkeeping |
| [fastboot](fastboot) | Speaks to a phone's bootloader, for the installer |
| [usbhost](usbhost) | Finds a phone on USB, for `lum` and the installer |
| [lumlink](lumlink) | The PC's end of the link to a phone |
| [testkeys](testkeys) | The virtual phone's stand-in for a maker's key store (tests only) |
