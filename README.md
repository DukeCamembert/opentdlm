# Open TDLM

![Open TDLM](.github/cover.jpg)

## What this is

A rewrite of *Le Mans 24 Hours* / *Test Drive: Le Mans* (PC, Infogrames / Eutechnyx, 1999) in Rust,
drawn with Bevy (wgpu). It runs natively on a modern 64-bit Windows PC and reads the data files of
a copy of the game that you supply.

The aim is behaviour identical to the original: physics, AI, timing, HUD, menus and sound were
rebuilt from the original program and checked against it, quirks included. Differences are limited
to the list under [Changes from the original](#changes-from-the-original). The [wiki](https://github.com/DukeCamembert/opentdlm/wiki) has the
[improvements over the original](https://github.com/DukeCamembert/opentdlm/wiki/Improvements-over-the-main-game)
and the [version history](https://github.com/DukeCamembert/opentdlm/wiki/Version-history).

**This repository contains no game code, assets or extracted files.** Single-player and offline
only.

## Status

| Area | State |
|------|-------|
| Menus, career and cups | All screens the original can reach are in place. |
| Race modes | All modes the original can reach, including the full 24 Hours with day and night, weather, pit stops and commentary. |
| Keyboard | Works. |
| DualShock 4 | Works. |
| Xbox controllers | Supported in code; not tested on real hardware. |
| Steering wheels (DirectInput) | Work, with force feedback. |
| Windows 11 | Tested. |
| Windows 10 | Not tested. |

Remaining work is mostly checking details by eye and ear against the original. Screens and
features the original cannot reach (demo leftovers, unfinished multiplayer, dead code) are out of
scope, as are online play and copy protection.

## Windows

You need Windows 11 (x86-64) with a graphics card that runs Direct3D 12 or Vulkan, and your own
copy of the game: an installed *Le Mans 24 Hours* / *Test Drive: Le Mans*, the original disc, or an
`.iso` of it.

### Install

Download `OpenTDLM-Setup.exe` from the Releases page and run it. It installs for the current
Windows user only, in `%LOCALAPPDATA%\Programs\Open TDLM`, without administrator rights, and adds
Start menu and desktop shortcuts. It then either finds an installed copy of the original game or
copies the game from the disc or `.iso` (without mounting it) into
`%LOCALAPPDATA%\Le Mans 24 Hours\game`.

Open TDLM appears in *Settings > Apps > Installed apps* and can be uninstalled there. Uninstalling
keeps the saves and does not touch the original game.

The executables are not signed. Windows SmartScreen may stop the setup; choose *More info > Run
anyway*. Each release lists the SHA-256 of its files in `SHA256SUMS`. A portable zip with the game
program, FFmpeg and the licences is also offered.

The game's videos (introduction, car selection) are Indeo Video 5, which Windows no longer
decodes. The setup and the zip include a small LGPL build of FFmpeg for them; its source is
published with each release. Without FFmpeg the game runs without videos.

### Updating

The setup and the launcher check for a newer release when they open; if there is one, they show a
notice with **See what's new**. The launcher's **Check for Updates** checks again on request. Without
internet the check fails quietly and the launcher works as usual. If one exists and you agree, it downloads `OpenTDLM-Setup.exe` from this project's
GitHub Releases page, checks it against the release's `SHA256SUMS` and opens it.

### The launcher

The shortcuts open the launcher. **Play** starts the game. **Check for Updates** is described
above. The update check is the only network access; the game itself never goes online.

### Files

| What | Where |
|------|-------|
| Program | `%LOCALAPPDATA%\Programs\Open TDLM` |
| FFmpeg, the decoder of the game's videos | `%LOCALAPPDATA%\Programs\Open TDLM\tools\ffmpeg` |
| Licences | `LICENSE.txt`, `THIRD-PARTY-LICENSES.txt` and `CREDITS.md` in the program folder |
| Game data copied from a disc | `%LOCALAPPDATA%\Le Mans 24 Hours\game` |
| Saves, records and settings | `%LOCALAPPDATA%\Le Mans 24 Hours\profile` |
| Music for *Music Source - Folder* | `%LOCALAPPDATA%\Le Mans 24 Hours\music` |

The original game's folder is only read, never written.

## Changes from the original

Everything not listed here behaves as in the original. New menu lines are translated into the
game's six languages (English, French, German, Spanish, Italian, Portuguese).

### New settings

| Setting | Where | Choices | Notes |
|---------|-------|---------|-------|
| Resolution | *Video Options* | The modes the monitor reports | Includes widescreen and ultrawide. The original offers 4:3 modes only. |
| Display Mode | *Video Options* | Windowed, **Borderless**, Fullscreen | Borderless is a window without borders of the chosen size, centred; at the monitor's resolution it covers the screen. Fullscreen is exclusive, in the monitor's mode of that size. |
| Controller Type | *Controller Options* | Keyboard, Gamepad, Wheel | Picks the device that drives, so a wheel resting off-centre or a drifting stick does not fight the keyboard. Each device keeps its own key map. |
| Sensitivity | *Calibrate Controller* | 0 to 100 | Shown in decimal instead of hexadecimal. Starts at the original's response and can also go lower. |
| Music Source | *Sound Options* | Audio CD, Folder, Media App | Audio CD works as in the original, with any music CD. Folder plays WAV, OGG, MP3 or FLAC files. Media App controls the player already running in Windows (tested with Spotify): *CD Track* skips the song and shows its title, *Music Volume* sets the player's volume. |
| CD Drive | *Sound Options*, with *Audio CD* | Automatic, or a drive with audio tracks | Picks the drive the music CD is read from. |
| Pause Music | *Sound Options* | **On**, Off | The original keeps the music playing in the pause menu. |
| Channels | *Sound Options* | The original's choices, plus Unlimited | With Unlimited no engine or effect is cut off on a full grid. |
| Car Detail | *Video Detail Options* | Low, Medium, High, **Max** | Max draws every car with its finest model, shadow and glow at any distance. Low, Medium and High are the original's. |
| HD Sky | *Video Detail Options* | **Off**, On | Uses `sky4.dat` from the installation: the same sky at twice the resolution. The original ships it but never uses it. |
| V-Sync | *Video Detail Options* | **Off**, On | Each frame waits for the monitor, so the image does not tear. |
| Frame Limit | *Video Detail Options* | **Off**, 30, 60, 75, 120, 144, 165, 240 | A ceiling on frames per second, in the menus and in races. |
| Interpolation | *Video Detail Options* | Off, **On** | Draws the cars and the camera between the last two race steps, so movement is smooth above 30 frames per second. The original draws one frame per race step. |
| Max Draw Distance | *Video Detail Options* | Off, **On** | Draws the objects of the whole map and the cars at any distance. The original draws only 17 cells of the track grid ahead of the camera. The weather fog does not change (it stays at 17 cells). |

### Other changes

- **HUD on wide screens.** The HUD is scaled by the screen height and anchored to the sides, so it
  keeps its proportions. The pit-stop view fills the screen.
- **Controllers.** DualShock 4 and Xbox controllers work in races, menus and the pause menu.
  On-screen hints show the buttons of the pad in use. Sticks and triggers are read as analogue
  axes, as the original does with an analogue device.
- **Steering wheels.** Read through DirectInput, with the original's force feedback effects and
  formula. They can be connected while the game runs.
- **Commentary in every language.** The original installs the commentary of one language only and
  is silent after switching language. The disc carries all six; `lm24-extract <disc or .iso>
  --commentary` copies them.
- **Menu timing.** List scrolling, sliding boxes and menu timers keep the original's pace at any
  frame rate. The original's arithmetic breaks above 1000 fps, so it needs a frame-rate cap; Open
  TDLM does not.
- **FPS counter.** F12 shows and hides the frames drawn per second and, during a race, the race
  steps per second in the top-right corner. 30 steps per second is real time; below that the
  computer cannot keep up and the race slows down. `LM24_FPS=1` starts with it shown, and every
  5 s a `fps:` line goes to the log. Each frame slower than 33 ms writes a `fps: slow frame` line
  with the time of the race, the HUD and the rest.
- **Saves** live in `%LOCALAPPDATA%` instead of the game folder.
- **Autosave.** The career is saved into the save in use after every race (all modes but the
  demo) and on exit, and the game loads that save at startup (its name is kept in
  `Save\save_in_use.txt`). In the 24 Hours the race is saved at every pit stop, with the
  original's GAME SAVED OK; Amateur and Professional then resume it, and a finished 24 Hours
  deletes it. Choosing Le Mans on the main menu keeps the save in use (the original switched to
  `default`).
- **Car setup in `lemans.ini`.** The file always keeps the player's own setup. The original also
  wrote it while a race was open, so quitting in the middle of a cup left the cup's imposed setup
  (and a fuel of 0 turned into 0.2) as the player's setup at the next start.
- **Recording helpers.** `LM24_AI_PLAYER=1` lets the AI drive the player's car for the whole
  session; `LM24_CAM_CAR=1` makes Page Down / Page Up point the TV cameras at another car (Home goes
  back); F10 hides and shows the race HUD (`LM24_NO_HUD=1` starts without it).

## Building from source

You need stable Rust with the MSVC toolchain.

```powershell
git clone https://github.com/DukeCamembert/opentdlm.git
cd opentdlm
$env:LM24_GAME_DIR="C:\path\to\Le Mans 24 Hours"   # the folder that contains Bin and Data
cargo run --release -p lm24-app
```

The videos need `ffmpeg.exe`: the game looks in `LM24_FFMPEG`, then in `tools\ffmpeg\` next to
the game program, then in `PATH`. Any FFmpeg build that decodes Indeo 5 works. The one the releases
ship is built on Linux with a MinGW-w64 cross compiler by `tools/ffmpeg/build.sh`:

```sh
CROSS=x86_64-w64-mingw32- sh tools/ffmpeg/build.sh ffmpeg-work ffmpeg-out
```

To build the setup:

```powershell
cargo build --release -p lm24-app -p lm24-setup --features lm24-app/no-console
target\release\lm24-setup.exe --pack target\release\lm24-app.exe dist\OpenTDLM-Setup.exe `
    tools/ffmpeg/ffmpeg.exe=ffmpeg-out\ffmpeg\ffmpeg.exe LICENSE.txt=LICENSE
```

Each `<path>=<file>` after the two programs is a file the setup installs at `<path>` in the install
folder. `lm24-setup.exe` also runs on its own; without a packed program it installs the
`lm24-app.exe` next to it, and nothing else.

The debug viewer opens the installed tracks, with a car on the grid if you pick one, and has a
tab for the textures, the frontend images, the loading screens, the track script maps and the
`.tga` and `.f24` files of any folder. It draws with the same code as the game and never writes
to the game folder:

```powershell
cargo run --release -p lm24-viewer                                  # the first installed track
$env:CAR = "LMCAR08"; cargo run --release -p lm24-viewer           # with that car on the grid
```

In the 3D view: right button and drag to turn, mouse wheel to zoom, `W A S D` to move, `Space` /
`Ctrl` to go up / down, `Shift` to go faster, `R` to reset the view. The panel also forces the
car's LOD model and has a Drawing section with the triangle edges (wireframe) and bilinear
filtering.

Releases are built by `.github/workflows/release.yml`, which only creates drafts; publishing is
manual. The release tag must be `v` plus the version in `crates/lm24-setup/Cargo.toml`, because the
update check compares the two.

### Crates

| Crate | Contents |
|-------|----------|
| `lm24-core` | Game folder lookup, fixed-step clock, units |
| `lm24-data` | Readers for the game's file formats, plain Rust |
| `lm24-engine` | The game in plain Rust: simulation, world, AI, sound, menus |
| `lm24-render-bevy` | Scene to GPU draws, with Bevy (wgpu) |
| `lm24-audio-cpal` | Sound output |
| `lm24-input-windows` | Steering wheels and force feedback (DirectInput) |
| `lm24-extract` | Copies game files from the disc or `.iso` |
| `lm24-setup` | Setup, launcher and update check |
| `lm24-app` | The game program |
| `tools/lm24-viewer` | Debug viewer: tracks and a car on the grid, drawn by the game's own renderer, plus the textures, frontend images and track script maps, in an egui interface |

## Known issues

- Xbox controllers have not been tried on real hardware.
- Windows 10 has not been tested.

Reports of anything that looks, sounds or drives differently from the original are welcome on the
Issues page.

## Licence

GPL-3.0-or-later; see `LICENSE`. FFmpeg, shipped as a separate program, is LGPL-2.1-or-later.
The Rust libraries keep their own licences, listed in `THIRD-PARTY-LICENSES.txt` (generated
from `tools/licenses/`). Details in `CREDITS.md`.

*Le Mans 24 Hours* and *Test Drive: Le Mans* and all their assets, trademarks and content belong to
their owners. Open TDLM is an independent project, not affiliated with or endorsed by them; it
ships none of their content and needs your own copy of the game.
