---
name: osr-render
description: Render osu! replays (.osr) to MP4 videos with skins, presets, hitsounds and a combo/accuracy/pp HUD. Use when the user asks to render, record or make a video of an osu! replay, or to manage render presets and skins.
---

# osr-render

Headless osu!standard replay renderer on this Mac (wgpu/Metal plus the hardware
H.264 encoder). It runs at about 4x realtime at 1080p60.

- Binary: `target/release/osr-render` in this repo
  (build it with `cargo build --release` in that repo if it is missing).
- Always pass `--json`. Every command prints JSON. `render` also streams
  `{"event":"progress",...}` lines before the final result line.
- The CLI never prompts. Exit codes: 0 ok, 1 usage/other, 2 missing input,
  map, preset or skin, 3 network, 4 GPU/ffmpeg.

## Render a replay

```bash
osr-render --json render ~/Downloads/<replay>.osr                 # preset picked automatically
osr-render --json render ~/Downloads/<replay>.osr --preset nomod  # named preset
osr-render --json batch ~/Downloads/a.osr ~/Downloads/b.osr       # several, one result line each
```

- Output: `out/<player> - <artist> - <title> [<diff>] +<mods>.mp4` in the repo.
  `-o <path>` overrides it. The result's `output` field holds the path.
- The replay filename must contain the beatmap ID (`..._osu_<id>_...`, as
  osu! names them), or pass `--beatmap <file.osu>`. Maps, songs and
  backgrounds are downloaded once into `cache/`.
- The result also includes `score` (300/100/50/miss, max combo, accuracy, pp),
  `hitsounds` (sounds placed, missing samples), `preset`, `skin`, `fps` and
  `realtime`.
- Long renders: run them in the background and wait for the final JSON line.
  Do not poll with sleep.

### How the preset is chosen

1. `--preset <name>` if given.
2. Otherwise the first replay mod listed in `~/.config/osr-render/config.toml`
   under `[mod_presets]` (currently `DT` and `NC` map to `dt`).
3. Otherwise `default_preset` (currently `nomod`).

The user's presets: `nomod` (Aristia skin) and `dt` (Rafis HDDT skin). Built-in
tiers: `preview` (720p30, no blur, fast), `default` (1080p60, 8x blur, no skin)
and `final` (16x blur, 40 Mbit/s).

### Flags that override the preset for one run

`--skin <name|path|none>`, `--width`, `--height`, `--fps`, `--blur-samples N`,
`--bitrate 20M`, `--background-dim 0..1`, `--background-blur <px>` (0 = sharp),
`--parallax <0..0.2>` (0 = off), `--judgement-size <x>`, `--no-result` (skip the
result screen), `--no-background`, `--no-audio`
(no music), `--no-hitsounds`, `--music-volume 0..1`, `--hitsound-volume 0..1`,
`--audio-offset <ms>` (positive = music later), `--no-hud` (also no keys,
hit error bar or result screen), `--start/--end <map ms>` (clip),
`--debug-frame <ms|mid|obj:N|result:MS>` (one PNG into `debug/` instead of a
video; `result:2500` = 2.5 s into the result screen), `--no-hd-fade`.

What the video shows by default: lazer score, accuracy and pp (top right),
combo (bottom left), a key overlay with press bars, counts and tapping BPM
(right), a hit error bar with UR (bottom centre), and an animated result screen
(7 s) at the end. Numbers roll like an odometer when they change.

## Presets

```bash
osr-render --json preset list          # names, default_preset, mod_presets, folder
osr-render --json preset show dt       # fully resolved values
```

Presets are TOML files in `~/.config/osr-render/presets/<name>.toml`. Every
field is optional; `extends = "<other>"` inherits, and anything unset falls
back to the built-in `default`:

```toml
description = "..."
extends = "nomod"
[video]  # width, height, fps, blur_samples, bitrate
[look]   # skin, background, background_dim, background_blur, parallax, cursor_size, beatmap_colors
[hud]    # combo, accuracy, pp, judgements, show_300, judgement_size, score, keys,
         # hit_error, result_screen, result_seconds
[audio]  # music, music_volume, hitsounds, hitsound_volume, offset_ms
```

Unknown keys are an error. To create a preset, write a new file. Do not
overwrite or delete the user's existing presets or `config.toml` without
asking.

## Skins

```bash
osr-render --json skin list
osr-render --json skin add ~/Downloads/<skin>.osk --name <short-name>
```

`skin add` extracts the skin into `skins/<name>/` in the repo and leaves the
`.osk` where it is. Use the name in a preset (`[look] skin = "<name>"`) or with
`--skin`.

## Other commands

- `osr-render --json inspect <osr>`: player, mods, map, header counts, and a
  `simulated` block (our own judging, accuracy and pp).
- `osr-render --json fetch <osr>`: download the map only.
- `osr-render --json doctor`: checks ffmpeg, the encoder and the GPU, and
  prints the out/debug/skins/config folders.

## Rules

- `out/` holds only videos the user asked for. Test renders and PNGs go to
  `debug/`.
- Never delete or move the user's replays, skins (`.osk`) or files in
  `~/.config/osr-render/`.
