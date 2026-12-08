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

- Output: `out/<player> - <artist> - <title> [<diff>] +<mods>.mp4` in the repo
  (no ` +<mods>` for a no-mod play).
  `-o <path>` overrides it. The result's `output` field holds the path.
- The beatmap is found by the replay's beatmap hash (osu! API, else public
  mirrors), so any replay filename works. Fallbacks: the ID in a lazer filename
  (`..._osu_<id>_...`), then `--beatmap <file.osu>`. Maps, songs, backgrounds
  and API answers are cached once in `cache/`.
- The result's `online` field has the osu! API data (needs credentials):
  `pp`, `rank`, `global_rank`, `stars`, `status`, `mapper`, `cover_url`,
  `avatar_url`, `country`, `ended_at`, `score_url`, `beatmap_url`.
- The result also includes `score` (300/100/50/miss, max combo, accuracy, pp),
  `hitsounds` (sounds placed, missing samples), `preset`, `skin`, `fps` and
  `realtime`.
- Next to each video: `<name>.json` (sidecar: map, player, play with official
  and computed pp, miss times in `video_s`, links, render stats) and
  `<name>.jpg` (1280×720 thumbnail: background, avatar, title, lazer mod
  icons, acc, combo, 300/100/50/miss counts, rank, pp). The result has `sidecar` and `thumbnail` paths.
  `--no-sidecar` / `--no-thumbnail` turn them off.
- `--around-miss [SECONDS]` (default 3): instead of the whole replay, one clip
  per miss or combo break, SECONDS before and after, nearby ones merged:
  `<name> - miss N.mp4` plus `<name> - misses.json/.jpg`. The result's
  `clips` lists them (`output` is null); no misses → `clips: []`.
- Long renders: run them in the background and wait for the final JSON line.
  Do not poll with sleep.

## Make a TikTok short

```bash
osr-render --json short ~/Downloads/<replay>.osr      # tiktok preset, full map
```

- Writes the folder `out/shorts/<score_id>/` (no online ID: the replay file
  name): `video.mp4` (1080×1920), `video.json` (sidecar), `cover.jpg` (a
  frame of the result screen), `caption.txt` and `post.json`
  (`"status": "ready"`, caption, hashtags, links, duration, a music note).
  `-o <folder>` sets the folder. Every render flag works (`--preset`,
  `--skin`, ...); `--around-miss` and `--debug-frame` are refused (exit 1).
- The video opens with a 1 s hook: the finished result screen, frozen and
  silent, then the play (`--hook <s>` changes it, `--hook 0` turns it off).
- A video longer than 600 s (TikTok's limit for now; `--max-seconds <s>`
  sets another) is cut to its best stretch: the steepest pp climb, the
  finish (and result screen) preferred, 1.5 s lead-in, no intro. `post.json`
  and the result have `highlight` (`start_ms`, `end_ms`, `finish`) or null.
  The cover is the hook frame.
- Face cam: `--facecam <video>` puts the recording in a 4:3 box (top-left
  on 9:16, beside the map info; left of the playfield on 16:9), hidden
  during the hook. It syncs by finding the song in the cam's audio, so the
  recording needs the game sound (desktop capture or speakers the mic
  hears). No match (exit 1) → ask the user, or pass `--facecam-offset <s>`
  (seconds into the cam where the song starts). The result and `post.json`
  have `facecam` (`offset_s`, `confidence`, `source`, `rect`); reuse
  `offset_s` for another render of the same recording.
- It never posts anything. Show the user the cover and caption and let them
  decide. A folder whose `post.json` says `"status": "posted"` is never
  overwritten (error).
- Music: say which song it is and that TikTok may mute copyrighted audio;
  the user decides per map (e.g. `--no-audio` and pick a sound in the app).

### How the preset is chosen

1. `--preset <name>` if given.
2. Otherwise the first replay mod listed in `~/.config/osr-render/config.toml`
   under `[mod_presets]` (currently `DT` and `NC` map to `dt`).
3. Otherwise `default_preset` (currently `nomod`).

The user's presets: `nomod` (Aristia skin) and `dt` (Rafis HDDT skin). Built-in
tiers: `preview` (720p30, no blur, fast), `default` (1080p60, 8x blur, no skin),
`final` (16x blur, 40 Mbit/s) and `tiktok` (1080×1920, 9:16 phone layout).

### Flags that override the preset for one run

`--skin <name|path|none>`, `--aspect 16:9|9:16`, `--width`, `--height`, `--fps`, `--blur-samples N`,
`--bitrate 20M`, `--background-dim 0..1`, `--background-blur <px>` (0 = sharp),
`--parallax <0..0.2>` (0 = off), `--judgement-size <x>`, `--no-intro` (skip the
map-stats intro), `--intro-seconds <s>` (default 5), `--no-result` (skip the
result screen), `--no-background`, `--no-audio`
(no music), `--no-hitsounds`, `--music-volume 0..1`, `--hitsound-volume 0..1`,
`--audio-offset <ms>` (positive = music later), `--no-hud` (also no keys,
hit error bar or result screen), `--start/--end <map ms>` (clip),
`--around-miss [s]`, `--max-seconds <s>` (cut a longer video to its best
stretch, see the short section; not with `--start/--end/--around-miss`),
`--hook <s>` (open with the frozen result screen), `--facecam <video>` and
`--facecam-offset <s>` (see the short section), `--no-sidecar`, `--no-thumbnail`,
`--debug-frame <ms|mid|obj:N|intro:MS|result:MS>` (one PNG into `debug/` instead of a
video; `intro:2500` = 2.5 s into the intro, `result:2500` = 2.5 s into the result screen),
`--progress pie|bar|off` and `--progress-time left|elapsed|off` override
`[hud].progress` and `[hud].progress_time`. The indicator defaults to off.
When enabled, the time label defaults to remaining time. `elapsed` shows
elapsed / total. Both use rate-adjusted time from the first object's start
to the last object's end, even in clips.

`--safe-zones` (with `--debug-frame` on a 9:16 video: tints the areas TikTok's
UI covers red, to check nothing important sits there), `--no-hd-fade`.

For TikTok / shorts use `--preset tiktok` (1080×1920, 60 fps, 9:16 phone
layout: playfield fitted to the width, map title, artist, difficulty, star
rating and mods plus score/acc/pp above it, combo,
counts, keys, player badge and hit error below, outside darkened; the intro
and result screen are rearranged into one column).
`--aspect 9:16` (or `16:9`) works with any preset: it fixes the shape and the
shorter of width/height sets the size (`--preset preview --aspect 9:16` is
720×1280). Other ratios are an error (exit 1). Without `aspect`, width ×
height are used as given, and a taller-than-wide size also gets the 9:16 layout.

What the video shows by default: a 5 s animated map-stats intro (banner artwork,
status, star rating, title/artist/diff/mapper, effective CS/AR/OD/HP/BPM/length,
total plays and mods, with muffled song-preview audio), then gameplay with lazer
score, accuracy with the live rank and
pp (top right), the player's avatar and name (top left), combo (bottom left),
a key overlay with presses and counts (right), live 300/100/50/miss counts
(bottom right), a hit error bar with UR (bottom centre), and an animated result screen
(7 s) at the end that is the thumbnail's card (avatar, map, lazer mod icons,
acc, combo, 300/100/50/miss, rank, pp, score) sliding in part by part. Score,
accuracy and pp count smoothly toward new values, like lazer.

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
[video]  # aspect ("16:9" | "9:16"), width, height, fps, blur_samples, bitrate
[look]   # skin, background, background_dim, background_blur, parallax, cursor_size, beatmap_colors
[hud]    # combo, accuracy, pp, judgements, show_300, judgement_size, score, keys,
         # hit_error, progress, progress_time, intro_screen, intro_seconds, result_screen, result_seconds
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

- `osr-render --json inspect <osr>`: player, mods, map (`found_by`: api,
  mirror, cache, score, filename or flag), header counts, `online` (API data)
  and a `simulated` block (our own judging, accuracy and pp).
- `osr-render --json auth status`: whether osu! API credentials are set and
  valid (`credentials_set`, `valid`). Credentials are `OSU_CLIENT_ID` and
  `OSU_CLIENT_SECRET` in the environment or in `credentials.env` (config dir
  or repo root). Never read or print that file; if credentials are missing,
  ask the user for them through a secret prompt, not chat.
- `osr-render --json fetch <osr>`: download the map only.
- `osr-render --json doctor`: checks ffmpeg, the encoder, the GPU and the
  osu! API credentials, and
  prints the out/debug/skins/config folders.

## Rules

- `out/` holds only videos the user asked for. Test renders and PNGs go to
  `debug/`.
- Never delete or move the user's replays, skins (`.osk`) or files in
  `~/.config/osr-render/`.
