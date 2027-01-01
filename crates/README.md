# What runs on the phone

Each folder below is one part (a Rust crate). A part that a program needs is named once, in the
[root Cargo.toml](../Cargo.toml).

## system

The programs that run on the phone.

| Part | What it does |
|---|---|
| [appd](system/appd) | Installs apps and starts each in its own box |
| [init](system/init) | The first process: start-up, storage, PIN, every other program |
| [lumd](system/lumd) | The phone's side of the developer link |
| [sensors](system/sensors) | Motion sensors |
| [shell](system/shell) | Everything you see: home, lock screen, quick settings, Settings, switcher |
| [webd](system/webd) | Fetches from the internet for apps: names, encryption, certificates |
| [wifid](system/wifid) | Wi-Fi |

## graphics

How things look and are drawn.

| Part | What it does |
|---|---|
| [glow](graphics/glow) | The night sky and its light, drawn by the processor for the start-up screens |
| [lumicon](graphics/lumicon) | App icons: a small vector format and its drawing |
| [place](graphics/place) | Cities, their place and time zone, for the sun in the background |
| [pngw](graphics/pngw) | Writes PNG pictures |
| [render](graphics/render) | The renderer: layers, glass, shadows and blur on the graphics chip |
| [style](graphics/style) | Colours, type sizes, spacing, corners and springs, in one place |
| [text](graphics/text) | Fonts and the drawing of letters |
| [ui](graphics/ui) | The toolkit: layout, gestures, motion |

## hardware

The parts of a phone, through the kernel's own interfaces.

| Part | What it does |
|---|---|
| [battery](hardware/battery) | Charge, charging, heat |
| [display](hardware/display) | The screen, straight through the kernel |
| [dmabuf](hardware/dmabuf) | Memory shared by the graphics chip and the screen |
| [input](hardware/input) | Touch and keys |
| [modlist](hardware/modlist) | Which kernel modules to load, in which order |
| [nl80211](hardware/nl80211) | What the Wi-Fi radio does while the phone sleeps |
| [power](hardware/power) | Processor and graphics clocks, cooling |
| [screen](hardware/screen) | Picks the best way to show a frame on this phone |

## vendor

The maker's drivers. The only place where Android names and protocols may appear (decision D78).

| Part | What it does |
|---|---|
| [apex](vendor/apex) | Driver packages of newer phones |
| [binder](vendor/binder) | The channel Android drivers talk over |
| [composer](vendor/composer) | The maker's screen driver |
| [gles](vendor/gles) | The maker's graphics driver |
| [hwsm](vendor/hwsm) | Directory of drivers, older kind (HIDL) |
| [props](vendor/props) | The settings drivers read |
| [sm](vendor/sm) | Directory of drivers, newer kind (AIDL) |
| [vendorrc](vendor/vendorrc) | Reads the maker's start-up scripts, device rules and security policy |
| [vintf](vendor/vintf) | Reads which drivers a phone says it has |
| [teekey](vendor/teekey) | A key that never leaves the secure world, through the maker's key store |
| [wifihal](vendor/wifihal) | The maker's Wi-Fi driver |

## storage

Partitions, images and files.

| Part | What it does |
|---|---|
| [avb](storage/avb) | Verified partitions: reads their signatures and hash trees |
| [bootimg](storage/bootimg) | Boot images: read, and rebuild with Lumen's start |
| [dm](storage/dm) | The kernel's device mapper: verified, encrypted and joined partitions |
| [ext4fmt](storage/ext4fmt) | Makes the ext4 file system of the data partition |
| [imgsig](storage/imgsig) | Signatures on Lumen's own images (post-quantum and classic together) |
| [lp](storage/lp) | Finds the partitions inside `super` |
| [lumfile](storage/lumfile) | The `.lum` app file |

## proto

What the programs say to each other.

| Part | What it does |
|---|---|
| [appproto](proto/appproto) | Between an app and the system; made from `schema/` |
| [lumproto](proto/lumproto) | Between a PC and the phone (developer link) |
| [pinproto](proto/pinproto) | Between the lock screen and the first process |
| [shotproto](proto/shotproto) | For screenshots |
| [webproto](proto/webproto) | Between an app and the fetch service |
| [wifiproto](proto/wifiproto) | Between Wi-Fi and Settings |

## base

What everything else stands on.

| Part | What it does |
|---|---|
| [broken](base/broken) | Broken input for the tests of everything that reads outside bytes (tests only) |
| [crypto](base/crypto) | The only door to cryptography: formally verified libraries, never self-written |
| [health](base/health) | What protects this phone and what does not, for Settings |
| [lsys](base/lsys) | The calls to the kernel that Rust's standard library lacks |
| [pinkey](base/pinkey) | The storage key, locked by the PIN and the phone's key hardware |
| [tls](base/tls) | Encrypted connections to websites: rustls on `crypto`'s verified ciphers (D157) |
