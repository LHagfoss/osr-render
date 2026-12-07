# osr-render

Headless osu!standard replay renderer. Give it an `.osr` and it outputs an MP4
with skin, hitsounds, motion blur, a live HUD and an animated result screen.

Rust + wgpu (Metal) + ffmpeg `h264_videotoolbox`. About 4x realtime at 1080p60
on Apple Silicon.

<p align="center">
  <img src="docs/gameplay.webp" width="100%" alt="Gameplay">
</p>

| Gameplay | Result screen |
| --- | --- |
| ![Gameplay](docs/gameplay.png) | ![Result](docs/result.png) |

## Features

- osu! skins (`.osk`), hitsounds, 8x sub-frame motion blur
- Blurred background with cursor parallax
- Lazer score, accuracy and pp that count smoothly toward each new value
- Player avatar and name, live rank next to the accuracy, key overlay with
  press counts, live 300/100/50/miss counts, hit error bar with UR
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

# One short clip per miss (2 s before and after each)
osr-render render replay.osr --around-miss 2

# Several replays in a row
osr-render batch a.osr b.osr c.osr

# Replay info, osu! API data and our own judging
osr-render inspect replay.osr
osr-render auth status

# Skins and presets
osr-render skin add Aristia.osk --name aristia
osr-render skin list
osr-render preset list
osr-render preset show default

# Preview one frame as a PNG in debug/
osr-render render replay.osr --debug-frame mid
```

Videos go to `out/<player> - <artist> - <title> [<diff>] +<mods>.mp4`, with a
`.json` (play details, miss times, links) and a `.jpg` thumbnail with lazer's mod icons and the 300/100/50/miss counts next to them.

![Thumbnail](docs/thumbnail.png)

If an exported MP4 plays sideways while its frames are upright, clear its
display rotation without re-encoding the video or audio:

```sh
ffmpeg -display_rotation:v:0 0 -i sideways.mp4 -map 0 -c copy -movflags +faststart upright.mp4
```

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
| `--around-miss [s]` | One clip per miss instead of the whole replay |
| `--no-sidecar` / `--no-thumbnail` | Skip the `.json` / `.jpg` |
| `--width` `--height` `--fps` `--bitrate` | Output format |

Run `osr-render render --help` for the full list.

## osu! API (optional)

Without a key, maps are found through public mirrors or the ID in a lazer
replay filename. With a key, any replay is matched by its beatmap hash, and
renders also get pp, rank, mapper, stars, avatar and cover.

1. Create an OAuth app at [osu! settings → OAuth](https://osu.ppy.sh/home/account/edit#oauth)
   (callback URL `http://localhost`).
2. Put its ID and secret in `credentials.env` (repo root or `~/.config/osr-render/`, git-ignored):

   ```
   OSU_CLIENT_ID=12345
   OSU_CLIENT_SECRET=...
   ```

3. `osr-render auth status`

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

## Credits

Mod icons are from [ppy/osu-resources](https://github.com/ppy/osu-resources)
(CC-BY-NC 4.0), downloaded on first use and not included here. Font:
[Nunito](https://fonts.google.com/specimen/Nunito) (OFL). osu! is a trademark of ppy Pty Ltd;
this project is not affiliated with it.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for local checks and the pull request workflow.
