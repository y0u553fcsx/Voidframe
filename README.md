<div align="center">

<img src="docs/icon.png" width="112" alt="voidframe logo">

# voidframe

**A small, fast photo viewer for Windows.**

Made by [@y0u553fcsx](https://github.com/y0u553fcsx)

[![Release](https://img.shields.io/github/v/release/y0u553fcsx/voidframe?label=release&color=1f5eff)](https://github.com/y0u553fcsx/voidframe/releases/latest)
[![CI](https://github.com/y0u553fcsx/voidframe/actions/workflows/ci.yml/badge.svg)](https://github.com/y0u553fcsx/voidframe/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-1f5eff)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-1f5eff)

[**Download**](https://github.com/y0u553fcsx/voidframe/releases/latest) ·
[Features](#features) ·
[Space preview](#preview-with-the-space-key) ·
[Formats](#supported-formats) ·
[Shortcuts](#keyboard-shortcuts) ·
[Building](#building-from-source)

<img src="docs/screenshots/viewer.png" width="860" alt="voidframe showing a picture with the filmstrip below it">

</div>

## Overview

voidframe opens your pictures quickly and stays out of the way. It covers everyday viewing, light editing and browsing a photo library, in a single executable that never goes online unless you ask it to check for updates. It is written in Rust with the [Rune](https://github.com/anomalyco/rune) UI toolkit, and leaves decoding to the codecs already in Windows.

| At a glance | |
| --- | --- |
| Download | 12.3 MB portable, 28.7 MB installer |
| Window on screen | about 0.12 s |
| Memory on the start page | about 45 MB |
| CPU when idle | none |

<sub>Version 0.1.0 on an Intel Core i7-10850H with Windows 11, after the first launch. The first launch takes longer while Windows prepares the graphics shaders. Memory use grows with the size of the picture on screen.</sub>

## Features

- **Viewing.** Page through a folder with the arrow keys or the filmstrip, zoom at the pointer, pan by dragging, go fullscreen or run a slideshow. Large pictures open as a preview and load at full resolution as you zoom in.
- **Preview with Space.** Select a picture in File Explorer or on the desktop and press <kbd>Space</kbd> to see it without opening voidframe. [How it works](#preview-with-the-space-key).
- **Editing.** Crop freely or to a fixed shape, rotate, flip, and adjust brightness, contrast, color and warmth. Nothing is written until you choose **Save** or **Save a copy**, and rotating a JPEG loses no quality.
- **Library.** Add the folders where you keep pictures, then search, sort and mark favorites across all of them.
- **Details.** See the camera, lens, exposure and date a picture was taken.
- **Everyday actions.** Copy, delete to the Recycle Bin, set as desktop background, show in folder, keep the window on top.
- **Appearance.** 47 color themes, each in light and dark, and an interface in ten languages: English, Arabic, Chinese, French, German, Japanese, Portuguese, Russian, Spanish and Turkish.

## Preview with the Space key

Look at a picture without opening voidframe: select it in File Explorer or on the desktop and press <kbd>Space</kbd>. Press <kbd>Space</kbd> again and it's gone.

<div align="center">
<img src="docs/screenshots/preview.png" width="620" alt="The Space preview showing a picture, with its name and size below it">
</div>

**Turn it on** in **Settings › Viewing › Preview with Space** (version 0.1.2 or later). It's off until you do.

| While the preview is open | Keys |
| --- | --- |
| Move to another picture | Arrow keys |
| Close it | <kbd>Space</kbd>, <kbd>Esc</kbd> or a click |

Animated GIFs play, and the preview uses your voidframe theme and language. <kbd>Space</kbd> works as usual while you rename a file, search, or type a name to jump to it.

This keeps a small voidframe process running in the background, started when you sign in. It listens for keys only while File Explorer or the desktop is in front, stores and sends nothing, and stops when you switch the setting off.

## Screenshots

| Library | Editor |
| :---: | :---: |
| ![Library](docs/screenshots/library.png) | ![Editor](docs/screenshots/edit.png) |

| Settings | Light theme |
| :---: | :---: |
| ![Settings](docs/screenshots/settings.png) | ![Light theme](docs/screenshots/light.png) |

## Installation

Download one of these from the [latest release](https://github.com/y0u553fcsx/voidframe/releases/latest):

| File | Use it to |
| --- | --- |
| `voidframe-<version>-setup.exe` | Install for your user account, with a Start menu entry and **Open with** for pictures. No administrator rights needed. |
| `voidframe-<version>-portable.zip` | Run voidframe without installing: unzip and open `voidframe.exe`. |

voidframe needs 64-bit Windows 10 or 11 and no other software. To uninstall it, use **Settings › Apps** in Windows.

### Make it your default photo viewer

In voidframe, open **Settings › Viewing** and choose **Make default**. Windows only lets you pick default apps yourself, so this opens voidframe's page in Windows' Default apps, where you choose it for each picture type. The installer offers the same link when it finishes.

> [!NOTE]
> The files are not code-signed, so Windows SmartScreen may show a warning the first time. Choose **More info › Run anyway** to continue. You can check a download against `SHA256SUMS.txt` in the release with `Get-FileHash <file>`.

### Updates

Open **Settings › About** and choose **Check for updates**. If there is a newer release, **Update now** downloads its installer from GitHub, checks it against the published SHA-256, installs it and opens voidframe again. Your settings stay as they are. The portable version opens the download page instead.

## Supported formats

| Format | View | Save edits |
| --- | :---: | :---: |
| JPEG, PNG, BMP | Yes | In place or as a copy |
| TIFF, GIF, ICO, JPEG XR | Yes, GIFs animated | As a copy |
| WebP | Yes, on current Windows | As a copy |
| HEIC / HEIF, AVIF, JPEG XL, camera raw | With the free extension from the Microsoft Store | As a copy |

If a format needs an extension, voidframe tells you which one. Copies are saved as JPEG, PNG, BMP or TIFF. Animated and multi-page files can be viewed but not edited. Embedded RGB color profiles are converted to sRGB, and a JPEG saved as a JPEG keeps its camera details.

## Keyboard shortcuts

| Action | Keys |
| --- | --- |
| Previous / next picture | <kbd>←</kbd> / <kbd>→</kbd>, <kbd>Page Up</kbd> / <kbd>Page Down</kbd> |
| First / last picture | <kbd>Home</kbd> / <kbd>End</kbd> |
| Zoom in / out | <kbd>+</kbd> / <kbd>-</kbd>, <kbd>↑</kbd> / <kbd>↓</kbd> |
| Fit to window / actual size / switch | <kbd>0</kbd> / <kbd>1</kbd> / <kbd>Z</kbd> |
| Fullscreen | <kbd>F</kbd> or <kbd>F11</kbd> |
| Slideshow / pause | <kbd>F5</kbd> or <kbd>S</kbd> / <kbd>Space</kbd> |
| Preview in File Explorer, when switched on | <kbd>Space</kbd> |
| Edit | <kbd>E</kbd> |
| Rotate right / left | <kbd>R</kbd> / <kbd>Shift</kbd>+<kbd>R</kbd> |
| Flip horizontally / vertically | <kbd>H</kbd> / <kbd>V</kbd> |
| Save / save a copy | <kbd>Ctrl</kbd>+<kbd>S</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> |

<details>
<summary>All other shortcuts</summary>

| Action | Keys |
| --- | --- |
| Open pictures | <kbd>Ctrl</kbd>+<kbd>O</kbd> |
| Copy | <kbd>Ctrl</kbd>+<kbd>C</kbd> |
| Delete to the Recycle Bin | <kbd>Del</kbd> |
| Add to favorites | <kbd>L</kbd> |
| Details | <kbd>I</kbd> |
| Filmstrip | <kbd>T</kbd> |
| Start page / library | <kbd>Ctrl</kbd>+<kbd>H</kbd> / <kbd>Ctrl</kbd>+<kbd>L</kbd> |
| Always on top | <kbd>Ctrl</kbd>+<kbd>T</kbd> |
| Settings | <kbd>Ctrl</kbd>+<kbd>,</kbd> |
| Close a menu, leave fullscreen, cancel an edit | <kbd>Esc</kbd> |

</details>

## Privacy

voidframe collects nothing. Its only network connection is to GitHub, and only when you press **Check for updates** or **Update now**. Settings, library folders, favorites and the last eight opened pictures are kept in `%APPDATA%\voidframe\prefs.json`. If the app crashes, it writes a report to its local logs folder and tells you at the next start.

## Building from source

You need stable Rust for `x86_64-pc-windows-msvc`, the Visual Studio C++ Build Tools and the Windows SDK. The first build downloads the pinned Rune revision.

```powershell
git clone https://github.com/y0u553fcsx/voidframe.git
cd voidframe
cargo build --release --locked
.\target\release\voidframe.exe
```

Run the same checks as CI before opening a pull request:

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

`python -P tools/release.py` builds the release files into `dist\`.

### Releasing an update

```powershell
python -P tools/bump.py
git commit -am "Release a new version"
git push
```

When `main` has a version that hasn't been released, GitHub Actions tests it, builds it and publishes the release. **Check for updates** finds it from then on.

<details>
<summary>Project layout</summary>

```text
src/
  main.rs         state, startup and keys
  wic.rs          decoding, saving and thumbnails through Windows
  loader.rs       background decoding
  thumbs.rs       background thumbnails
  edit.rs         rotating, cropping and adjusting pixels
  viewer.rs       zoom and pan
  library.rs      library folders
  win.rs          clipboard, desktop background, always on top
  setup.rs        installer and uninstaller
  defaults.rs     the default photo viewer option
  preview.rs      the Space key's preview in File Explorer
  update.rs       checking for and fetching updates
  ui.rs, ui/      viewer, editor, library, settings and setup windows
  i18n/, themes.rs  generated translations and themes
tools/            release, icon and translation scripts
```

To change a translation, edit `tools/i18n/<language>.txt` (one line per string in `tools/i18n/en.txt`) and run `python -P tools/gen_i18n.py`.

</details>

<details>
<summary>Rendering the screenshots</summary>

```powershell
$env:VOIDFRAME_CLEAN = "1"
cargo run --features tooling -- --snap viewer.png --size 1100x700 --at 2 "C:\Pictures\photo.jpg"
cargo run --features tooling -- --snap edit.png --size 1100x700 --at 2 --scene edit "C:\Pictures\photo.jpg"
```

Scenes are listed in `src/main.rs`. `VOIDFRAME_LIBRARY=<folder>` fills the library, and `VOIDFRAME_SETUP=install` shows the installer.

</details>

## Acknowledgements

- [Rune](https://github.com/anomalyco/rune), the UI toolkit.
- [voidreel](https://github.com/m4hmvd/voidreel), the companion video player whose interface code voidframe started from (MIT).
- [OpenCode](https://github.com/anomalyco/opencode) for the color themes (MIT, Copyright (c) 2025 opencode).
- [Lucide](https://lucide.dev) for the settings and home icons (ISC).
- [Inter](https://rsms.me/inter/) by Rasmus Andersson (SIL Open Font License 1.1, see `assets/fonts/Inter-OFL.txt`).

## License

[MIT](LICENSE) © 2026 [y0u553fcsx](https://github.com/y0u553fcsx). Parts from voidreel © 2026 [m4hmvd](https://github.com/m4hmvd).
