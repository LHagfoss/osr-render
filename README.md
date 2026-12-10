# osr-render

Headless osu!standard replay renderer. Give it an `.osr` and it outputs an MP4
with skin, hitsounds, motion blur, a live HUD and an animated result screen.

Rust + wgpu + FFmpeg. About 4x realtime at 1080p60 on Apple Silicon
with VideoToolbox.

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

## Install

GitHub Releases provide macOS (Apple Silicon), Linux (x86-64 and ARM64), and
Windows (x86-64) binaries. The installers verify the archive against that
release's SHA-256 checksums.

**macOS and Linux**

```bash
curl -fsSL https://raw.githubusercontent.com/LHagfoss/osr-render/main/scripts/install.sh -o install.sh
bash install.sh
```

**Windows PowerShell**

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/LHagfoss/osr-render/main/scripts/install.ps1 -OutFile install.ps1
& ./install.ps1
```

Add the installer directory (`~/.local/bin` by default) to PATH. Use
`--version X.Y.Z` or `-Version X.Y.Z` to install a specific release. Set
`--bin-dir` or `-BinDir` to choose a different destination.

Install FFmpeg on PATH with VideoToolbox or libx264 support. Rendering needs
a compatible graphics driver for Metal on macOS, Vulkan on Linux, or
DirectX 12/Vulkan on Windows. On a minimal Linux install, install a system
font such as `fonts-dejavu-core` on Debian or Ubuntu for offline text rendering.
Run `osr-render doctor` to check your setup.

Released builds store videos, skins, and caches under the OS's local user-data
directory in `osr-render`. Run `osr-render doctor` to see the exact paths.
Set `OSR_RENDER_HOME` to choose a different directory.

For a source build, install Rust and run `cargo build --locked --release`.
Source builds default to using the checkout for videos, skins, and caches.

## CI and releases

Pull requests and pushes to `main` run formatting checks, Clippy, and tests.
Pull requests also build packages and smoke-test both installers. Manually run
**Rust CI and release** to download packages for a branch. To publish, push a `vX.Y.Z` tag
matching the version in `Cargo.toml`. GitHub publishes the archives and
`SHA256SUMS` after every platform passes.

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

# A 9:16 TikTok folder (video, cover, caption), then send it to your TikTok drafts
osr-render short replay.osr
osr-render caption out/<play>/tiktok/           # redo the caption after changing [caption]
osr-render publish tiktok out/<play>/tiktok/

# YouTube: a Short (best part, under a minute) and the full play as a normal video
osr-render yt-short replay.osr               # out/<play>/youtube-short/
osr-render video replay.osr                  # out/<play>/youtube-video/, 16:9, full map
osr-render all replay.osr                    # TikTok short + yt-short + video
osr-render publish youtube out/<play>/youtube-short/ out/<play>/youtube-video/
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

## TikTok drafts (optional)

`publish tiktok` uploads a short to your TikTok inbox as a draft; you add
the caption and post from the app. Nothing is posted publicly.

1. Create an app at [TikTok for Developers](https://developers.tiktok.com/)
   with Login Kit and the Content Posting API, redirect URI
   `http://localhost:8723/callback`, scopes `user.info.basic` and
   `video.upload`. In sandbox mode, add your account as a target user.
2. Put `TIKTOK_CLIENT_KEY` and `TIKTOK_CLIENT_SECRET` in `credentials.env` or
   `.env` (git-ignored).
3. `osr-render auth tiktok` opens the login page; the token is stored in
   `cache/tiktok/` and refreshed automatically.

## Config

Presets and settings live in `~/.config/osr-render/`:

```toml
# config.toml
default_preset = "nomod"

[mod_presets]
DT = "dt"
NC = "dt"

# Short captions; every key is optional. A part whose {placeholder} has no
# value (no pp on an unranked map, no mods) is left out.
[caption]
hook = ["{pp}pp", "{result}", "on {title}", "[{version}]", "+{mods}"]
hashtags = ["osu", "osugame", "fyp"]
max_hashtags = 6

[caption.mod_hashtags]
DT = ["doubletime"]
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

[audio]
# Loudness-normalize the final mix to -14 LUFS (true peak -1 dBTP), what
# YouTube and TikTok play at. On in the final, tiktok and yt-short presets.
normalize = true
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

## Roadmap

Planned Shorts formats and thumbnails are in [docs/roadmap.md](docs/roadmap.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for local checks and the pull request workflow.

## YouTube Shorts (optional)

1. Create a YouTube channel and enable **YouTube Data API v3** in your
   [Google Cloud project](https://console.cloud.google.com/apis/library/youtube.googleapis.com).
2. In Google Auth Platform, configure the consent screen for an External
   audience, add the `https://www.googleapis.com/auth/youtube.upload` scope,
   and create a **Desktop app** OAuth client (leave "Use this client for an
   AI-powered agent" unchecked). In Testing, add the uploading Google
   account under **Audience › Test users**, or the login shows "Access
   blocked … Error 403: access_denied"; a Testing login expires after
   7 days. Publish the consent screen to production for a longer-lived
   refresh token.
3. Save the client ID and secret privately as `YOUTUBE_CLIENT_ID` and
   `YOUTUBE_CLIENT_SECRET` in `credentials.env`. Run
   `osr-render auth youtube` and approve access in your browser. The token
   is stored in `cache/youtube/token.json`.
4. Run `osr-render publish youtube out/<play>/youtube-short/` for a vertical Short
   up to three minutes long. The upload is private and uses the caption hook
   as the title, with the caption, map and score URLs, and hashtags in the
   description. [YouTube displays Shorts description URLs as plain text](https://support.google.com/youtube/answer/13748639). Change visibility in YouTube Studio when ready.

The account you sign in with must own a YouTube channel: without one the
upload fails with `youtubeSignupRequired`. For a Brand Account channel,
pick it on Google's channel chooser during `auth youtube`.

`auth youtube --check` checks the stored login without contacting Google.
`auth youtube --no-open` prints a local link for manual sign-in.
`osr-render yt-short` goes straight into the best stretch of the play (at
most 58 s: YouTube blocks a Short over a minute that has a Content ID music
claim, which almost every osu! song gets). It has no intro or result screen
and opens with a zoom-and-flash cut and ends on a fade to black, each with
a soft synthesized whoosh (preset `[edit] transitions`, `transition_sound`).
For its first ~2 s the play's pp, accuracy, FC or misses, mods and stars
pop up in big text (`[edit] hook_text`; `--hook-text` / `--no-hook-text`
on any render). With `[edit] beat_pulse = true` (off by default) the
playfield bumps up about 2.5% on every beat of a kiai section and settles
over 150 ms.
`osr-render video`
makes the full play as a normal 16:9 video (`final` preset) in
`out/<play>/youtube-video/`; it uploads without `#Shorts`, links as `watch?v=`, and
uses the 16:9 play card `video.jpg` as its thumbnail. A claim on a normal
video usually only moves its ad revenue to the song's owner.

The folder's `cover.jpg` becomes the video's thumbnail (`--no-cover` skips
it; `--cover-only` sets it on a video that is already uploaded). YouTube
only accepts custom thumbnails from a
[phone-verified channel](https://www.youtube.com/verify).
Successful uploads add a `youtube` record to `post.json` and a line to
`cache/youtube/ledger.jsonl`. Pass `--force` to upload a folder again.
