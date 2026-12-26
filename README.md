# voidframe

<p align="center"><img src="docs/icon.png" width="128" alt="voidframe logo"></p>

<p align="center">
  A small, fast photo viewer for Windows, built with Rust and <a href="https://github.com/anomalyco/rune">Rune</a>.<br>
  <a href="https://github.com/y0u553fcsx/voidframe/releases/latest"><b>Download the latest release</b></a>
</p>

![voidframe showing a picture](docs/screenshots/viewer.png)

| | |
| --- | --- |
| ![Start page](docs/screenshots/home.png) | ![Library](docs/screenshots/library.png) |
| ![Cropping a picture](docs/screenshots/edit.png) | ![Settings](docs/screenshots/settings.png) |
| ![A light theme](docs/screenshots/light.png) | ![Installer](docs/screenshots/setup.png) |

voidframe is the photo counterpart of [voidreel](https://github.com/m4hmvd/voidreel) and shares its look, themes and languages.

## Install

Download `voidframe-<version>-setup.exe` from [Releases](https://github.com/y0u553fcsx/voidframe/releases/latest) and run it. It installs for your user only, with no admin rights needed. Or take `voidframe-<version>-portable.zip`, unzip it and run `voidframe.exe`. The files aren't code-signed, so Windows SmartScreen may warn the first time: choose **More info → Run anyway**.

It runs on 64-bit Windows 10 and 11, as one file with nothing else to install.

## What it does

- **Looks through folders.** Open a picture, or drop pictures or a folder on the window, and page through the rest of the folder with the arrow keys or the filmstrip.
- **Zooms and pans.** The wheel zooms at the pointer, dragging moves the picture, and a double-click switches between fitting the window and actual size. Large pictures open as a preview and load every pixel when you zoom in.
- **Edits.** Crop (free or to a shape), rotate, flip, and adjust brightness, contrast, color and warmth. Nothing is written until you choose **Save** or **Save a copy**. Turning a JPEG only changes its orientation tag, so it loses no quality.
- **Keeps a library.** Add the folders where you keep pictures and voidframe shows everything inside them as a grid to search, sort and filter by favorites.
- **The rest.** Slideshow, details with camera settings, copy, delete to the Recycle Bin, set as desktop background, show in folder, fullscreen, always on top.
- **47 color themes** in light and dark, and ten languages.

## Formats

Windows decodes the pictures (Windows Imaging Component), which is why voidframe is small. Out of the box that means JPEG, PNG, GIF (animated), BMP, TIFF, ICO, JPEG XR and, on current Windows, WebP. HEIF/HEIC, AVIF, JPEG XL and camera raw files open once their free extension from the Microsoft Store is installed; voidframe says which one is missing. Embedded RGB color profiles are converted to sRGB.

Edits can be saved as JPEG, PNG, BMP or TIFF. A JPEG saved as a JPEG keeps its camera details. Animated and multi-page files can be viewed but not edited.

## Keys

| Action | Keys |
| --- | --- |
| Previous / next picture | Left / Right, Page Up / Page Down |
| First / last picture | Home / End |
| Zoom in / out | + / -, Up / Down |
| Fit to window / actual size / switch | 0 / 1 / Z |
| Rotate right / left | R / Shift+R |
| Flip horizontally / vertically | H / V |
| Edit | E |
| Save / save a copy | Ctrl+S / Ctrl+Shift+S |
| Copy | Ctrl+C |
| Delete | Del |
| Add to favorites | L |
| Details | I |
| Filmstrip | T |
| Slideshow / pause it | F5 or S / Space |
| Fullscreen | F or F11 |
| Open pictures | Ctrl+O |
| Start page / library | Ctrl+H / Ctrl+L |
| Always on top | Ctrl+T |
| Settings | Ctrl+, |
| Close a menu, leave fullscreen, drop an edit | Esc |

## What it stores

Settings, library folders, favorites and the last eight opened pictures are in `%APPDATA%\voidframe\prefs.json`. Thumbnails come from Windows' own cache. If voidframe crashes it writes `crash.txt` to its logs folder and says so at the next start. voidframe makes no network connections.

## Build and test

Install stable Rust for `x86_64-pc-windows-msvc`, the Visual Studio C++ Build Tools and the Windows SDK. Cargo downloads the pinned Rune revision on the first build.

```powershell
cargo build --release --locked
.\target\release\voidframe.exe "C:\Pictures\photo.jpg"
```

The checks CI runs:

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

`python -P tools/release.py` builds the size-optimised executable and puts the installer, the portable zip and `SHA256SUMS.txt` in `dist\`. The installer is voidframe itself with a short footer; it uses Rune's per-user installer and removes itself from Settings › Apps.

The images in `docs/screenshots` are rendered by voidframe without a window:

```powershell
$env:VOIDFRAME_CLEAN = "1"
cargo run --features tooling -- --snap viewer.png --size 1100x700 --at 2 "C:\Pictures\photo.jpg"
cargo run --features tooling -- --snap edit.png --size 1100x700 --at 2 --scene edit "C:\Pictures\photo.jpg"
```

Scenes are listed in `src/main.rs`. `VOIDFRAME_LIBRARY=<folder>` fills the library, and `VOIDFRAME_SETUP=install` shows the installer.

## Project layout

```text
src/
  main.rs         state, startup, keys
  wic.rs          decoding, saving and thumbnails through Windows
  loader.rs       background decoding; thumbs.rs does the thumbnails
  edit.rs         turning, cropping and adjusting pixels
  viewer.rs       zoom and pan
  library.rs      the watched folders
  win.rs          clipboard, wallpaper, always on top
  ui.rs, ui/      the window: viewer, editor, library, settings, setup
  setup.rs        installer and uninstaller logic
  i18n/tables.rs  translations (generated)
  themes.rs       themes (generated)
tools/            release, icon and translation scripts
```

To change a translation, edit `tools/i18n/<language>.txt` (one numbered line per English string in `tools/i18n/en.txt`) and run `python -P tools/gen_i18n.py`.

## Credits

- [Rune](https://github.com/anomalyco/rune), the UI toolkit.
- [voidreel](https://github.com/m4hmvd/voidreel) (MIT), whose interface code voidframe started from.
- Color themes from [OpenCode](https://github.com/anomalyco/opencode), MIT License, Copyright (c) 2025 opencode.
- The settings and home icons from [Lucide](https://lucide.dev), ISC License.
- [Inter](https://rsms.me/inter/), SIL Open Font License 1.1 (`assets/fonts/Inter-OFL.txt`).

voidframe itself is under the [MIT License](LICENSE).
