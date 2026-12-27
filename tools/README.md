# Tools

Programs for the PC, and programs that measure a phone. None of them is part of what a phone gets.
Build commands are in `xtask` (`cargo xtask` lists them).

| Tool | What it does |
|---|---|
| [lum](lum) | Talks to a phone that runs Lumen: files, logs, screenshots, apps |
| [installer](installer) | Puts Lumen on a phone, and back |
| [corpus](corpus) | Reads the firmware of many phones and says what Lumen would get wrong |
| [sim](sim) | The home screen in a window on the PC |
| [web](web) | The same in a browser, for the website |
| [probe](probe) | Asks a phone what its hardware is |
| [stylesheet](stylesheet) | Draws the whole style as one picture |
| [cpuprof](cpuprof), [systrace](systrace) | Where processor time goes; which kernel calls a program makes |
| [speedbench](speedbench), [scenebench](scenebench) | Speed measurements |
| [fastboot](fastboot), [usbhost](usbhost), [lumlink](lumlink) | Parts of the tools above: the bootloader's protocol, USB, the link to a phone |
