# osr-render

Headless osu!standard replay renderer. Give it an `.osr` and it outputs an MP4
with skin, hitsounds, motion blur, a live HUD and an animated result screen.

Rust + wgpu (Metal) + ffmpeg `h264_videotoolbox`. About 4x realtime at 1080p60
on Apple Silicon.

![Gameplay](docs/gameplay.gif)

| Gameplay | Result screen |
| --- | --- |
| ![Gameplay](docs/gameplay.jpg) | ![Result](docs/result.jpg) |

## Features

- osu! skins (`.osk`), hitsounds, 8x sub-frame motion blur
- Blurred background with cursor parallax
- Lazer score, accuracy and pp, with odometer-style rolling numbers
- Key overlay with press counts and tapping BPM, hit error bar with UR
- Animated result screen with the replay's official numbers
- Presets per mod (e.g. one skin for nomod, another for DT)

## Requirements

- macOS on Apple Silicon (Metal, VideoToolbox)
- Rust (stable) and `ffmpeg` on `PATH`

```bash
cargo build --release
./target/release/osr-render doctor
```

## Usage

```bash
# Render a replay. The beatmap, audio and background are downloaded and cached.
osr-render render ~/Downloads/replay.osr

# Pick a preset or skin, write somewhere else
osr-render render replay.osr --preset dt --skin aristia -o clip.mp4

# Several replays in a row
osr-render batch a.osr b.osr c.osr

# Replay info and our own judging
osr-render inspect replay.osr

# Skins and presets
osr-render skin add Aristia.osk --name aristia
osr-render skin list
osr-render preset list
osr-render preset show default

# Preview one frame as a PNG in debug/
osr-render render replay.osr --debug-frame mid
```

Videos go to `out/<player> - <artist> - <title> [<diff>] +<mods>.mp4`.

Every command takes `--json` for machine-readable output; `render` streams
progress lines. Useful render flags:

| Flag | What it does |
| --- | --- |
| `--background-blur <px>` / `--parallax <f>` | Background look (0 = off) |
| `--background-dim <0-1>` | Background darkness |
| `--judgement-size <f>` | Size of 300/100/50/miss popups |
| `--no-hud` / `--no-result` | Hide the HUD / skip the result screen |
| `--blur-samples <n>` | Motion blur sub-frames (1 = off) |
| `--start <ms>` / `--end <ms>` | Render part of the map |
| `--width` `--height` `--fps` `--bitrate` | Output format |

Run `osr-render render --help` for the full list.

## Config

Presets and settings live in `~/.config/osr-render/`:

```toml
# config.toml
default_preset = "nomod"

[mod_presets]
DT = "dt"
NC = "dt"
```

```toml
# presets/dt.toml
description = "DT plays"
extends = "default"

[look]
skin = "rafis-hddt"
background_blur = 15.0
parallax = 0.03

[hud]
keys = true
hit_error = true
result_screen = true
```

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Agents working in this repo: read `AGENTS.md`, `PROGRESS.md` and
`skill/SKILL.md`.
