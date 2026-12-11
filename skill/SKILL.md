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

- Writes the folder `out/<play>/tiktok/`, where `<play>` is
  `<Title> [<Diff>] +MODS - <player> (<score id>)` (no online ID: the replay
  file name), shared by all templates of that play: `video.mp4` (1080×1920), `video.json` (sidecar), `cover.jpg` (a
  portrait score card), `caption.txt` and `post.json`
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
- Face cam: `--facecam <video>` puts the recording in a rounded 3:2 box
  (preset `[facecam] shape`, `corners`) (top-left
  on 9:16, beside the map info; left of the playfield on 16:9), hidden
  during the hook. It syncs by the song in the cam's audio or by the key
  taps its mic heard (checked against the replay's presses), whichever
  matches more clearly; a recording of
  another play is refused. No match (exit 1) → ask the user, or pass `--facecam-offset <s>`
  (seconds into the cam where the song starts). The result and `post.json`
  have `facecam` (`offset_s`, `confidence`, `source`, `rect`); reuse
  `offset_s` for another render of the same recording.
- Mic: a recording with two audio tracks (OBS profile `osr-handcam`: track 1
  game, track 2 mic) gets the mic mixed in. The mic is levelled a little under
  the music (`--mic-volume 1`; 2 is louder). `--mic-volume <v>`, `--no-mic`,
  preset `[facecam] mic`, `mic_volume`, `delay_ms`. `--facecam-delay <ms>`
  shows the picture earlier when the hands look late (the user's camera: 35).
  `--facecam-crop x,y,w,h` (fractions of the picture, preset `crop`) picks the
  part to show and `--facecam-gamma <g>` (`gamma`) brightens it; look at a
  frame of the recording first. One recording can hold
  many plays: keep OBS's file name (`2026-12-10 17-08-08.mp4`), since it and
  the replay's time tell tries of the same map apart.
- It never posts anything. Show the user the cover and caption and let them
  decide. A folder whose `post.json` says `"status": "posted"` is never
  overwritten (error).
- Caption: line 1 hook (`460pp FC on <title> [<diff>] +DTHD`), line 2
  details (acc, stars, map rank, player, artist/mapper), line 3 hashtags
  (base + `#fullcombo` + per-mod + song words, max 6). The user's
  `[caption]` table in `config.toml` overrides any part (`hook`, `details`,
  `hashtags`, `mod_hashtags`, `fc_hashtags`, `song_hashtags`,
  `max_hashtags`); a segment whose `{placeholder}` has no value is dropped.
  Placeholders: `title version artist creator mods acc result pp stars
  map_rank player combo max_combo misses grade`. Don't edit the user's
  config; suggest the TOML.
- `osr-render --json caption <folder>...` rewrites `caption.txt` and
  `post.json`'s caption/hashtags from `video.json` with the current template,
  without rendering (refused for `"posted"` folders).

## Send a short to TikTok drafts

```bash
osr-render --json auth tiktok --check          # logged in? no network
osr-render auth tiktok                         # user logs in in the browser (blocks ≤5 min)
osr-render --json publish tiktok out/<play>/tiktok/
osr-render --json publish tiktok --status out/<play>/tiktok/   # uploaded → drafted
```

- Only after the user approved that video. It goes to the `lagos_osu`
  inbox/drafts, never public; the user pastes the caption (in the result's
  `caption`) and posts from the app.
- `auth tiktok` needs `TIKTOK_CLIENT_KEY` / `TIKTOK_CLIENT_SECRET`
  (environment, `credentials.env` or the repo `.env`; missing → exit 2, ask
  through a secret prompt) and the redirect URI
  `http://localhost:8723/callback` registered on the TikTok app. Run it in
  the background and tell the user to log in; `--no-open` prints the URL
  instead of opening it. The token is in `cache/tiktok/token.json`, refreshed
  automatically; never read or print it.
- `publish tiktok <folder>...` uploads `video.mp4` and waits up to 1 min.
  TikTok often needs 10+ minutes, so `post.json` `"status"` is `"uploaded"`
  until `osr-render --json publish tiktok --status <folder>...` sees
  `tiktok_status: SEND_TO_USER_INBOX` and sets `"drafted"` (`"failed"` with
  `fail_reason` if rejected). `post.json` › `tiktok` has `publish_id`; every
  upload goes to `cache/tiktok/ledger.jsonl`. An `"uploaded"`, `"drafted"`
  or `"posted"` folder is refused (exit 1) unless `--force`. Network/API
  errors exit 3. Check `--status` later instead of polling in a loop.

### How the preset is chosen

1. `--preset <name>` if given.
2. Otherwise the first replay mod listed in `~/.config/osr-render/config.toml`
   under `[mod_presets]` (currently `DT` and `NC` map to `dt`).
3. Otherwise `default_preset` (currently `nomod`).

The user's presets: `nomod` (Aristia skin) and `dt` (Rafis HDDT skin). Built-in
tiers: `preview` (720p30, no blur, fast), `default` (1080p60, 8x blur, no skin),
`final` (8x blur, 40 Mbit/s) and `tiktok` (1080×1920, 9:16 phone layout).

### Flags that override the preset for one run

`--skin <name|path|none>`, `--aspect 16:9|9:16`, `--width`, `--height`, `--fps`, `--blur-samples N`,
`--bitrate 20M`, `--max-realtime X` (speed cap, 0 = uncapped; presets default to 2), `--full-speed` (no cap, normal priority), `--background-dim 0..1`, `--background-blur <px>` (0 = sharp),
`--parallax <0..0.2>` (0 = off), `--playfield-zoom <0.5..1>` (below 1 = zoomed out), `--cursor-size <x>`
(preset `[look] cursor_size`; 1 = osu!'s size, 0 = hidden, default 0.5), `--judgement-size <x>`, `--no-intro` (skip the
map-stats intro), `--intro-seconds <s>` (default 5), `--no-result` (skip the
result screen), `--no-background`, `--no-audio`
(no music), `--no-hitsounds`, `--hitsounds-from skin|map` (default skin; map = the beatmap's custom samples first), `--music-volume 0..1`, `--hitsound-volume 0..1`,
`--audio-offset <ms>` (positive = music later), `--no-hud` (also no keys,
hit error bar or result screen), `--start/--end <map ms>` (clip),
`--around-miss [s]`, `--max-seconds <s>` (cut a longer video to its best
stretch, see the short section; not with `--start/--end/--around-miss`),
`--hook <s>` (open with the frozen result screen), `--hook-text`/`--no-hook-text`
(big "1037pp • 99.11% • FC" / "+DTHD • 8.86 stars" text over the first ~2 s;
preset `[edit] hook_text`, on for yt-short), `--facecam <video>` and
`--facecam-offset <s>` (see the short section), `--no-sidecar`, `--no-thumbnail`,
`--debug-frame <ms|mid|obj:N|intro:MS|result:MS>` (one PNG into `debug/` instead of a
video; `intro:2500` = 2.5 s into the intro, `result:2500` = 2.5 s into the result screen),
`--progress pie|bar|off` and `--progress-time left|elapsed|off` override
`[hud].progress` and `[hud].progress_time`. The indicator defaults to off.
When enabled, the time label defaults to remaining time. `elapsed` shows
elapsed / total. Both use rate-adjusted time from the first object's start
to the last object's end, even in clips.

`--safe-zones` (with `--debug-frame` on a 9:16 video: tints the areas TikTok's
UI covers red, to check nothing important sits there: the ~6% each side the
feed crops on tall phones, the top 12% under the tabs, the bottom 18% under
the caption and the button column right of 83%; `src/sim/layout.rs` › `SAFE`),
`--no-hd-fade`.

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
[video]  # aspect ("16:9" | "9:16"), width, height, fps, blur_samples, bitrate, max_realtime (0 = uncapped), low_priority
[look]   # skin, background, background_dim, background_blur, parallax, playfield_zoom, cursor_size, beatmap_colors
[hud]    # combo, accuracy, pp, judgements, show_300, judgement_size, score, keys, map_card (16:9 map card), map_card_pos (top-center|top-left|bottom-right), edge_shade (16:9 top/bottom gradients), safe_area (9:16: tiktok|youtube),
         # hit_error, progress, progress_time, intro_screen, intro_seconds, result_screen, result_seconds
[audio]  # music, music_volume, hitsounds, hitsound_volume, hitsound_source (skin|map), offset_ms,
         # normalize (final mix to -14 LUFS, -1 dBTP; on for final, tiktok, yt-short)
[edit]   # transitions (zoom/flash cut in, fade out), transition_sound (whoosh volume, 0 = off),
         # hook_text (big pp / acc / FC / mods / stars text over the first ~2 s),
         # beat_pulse (playfield zoom bump on each beat during kiai)
```

Built-ins: `preview`, `default`, `final`, `tiktok`, `yt-short`.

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
- `osr-render --json auth tiktok --check`: whether a TikTok login is stored
  (`logged_in`, `scope`, expiry times; never the token).
- `osr-render --json fetch <osr>`: download the map only.
- `osr-render --json doctor`: checks ffmpeg, the encoder, the GPU and the
  osu! API credentials, and
  prints the out/debug/skins/config folders.
- `osr-render --json library [--stale] [--rerender]`: every template folder
  in `out/` with `state` (`current`, `stale`, or `unknown` for folders made
  before versioning) and `reasons` (look version went up, preset settings,
  skin files or the replay changed). `--rerender` re-renders the out-of-date
  ones with the flags saved in their post.json; folders whose `status` is
  uploaded, drafted or posted are never touched. Old folders saved no flags:
  render flags given to `library` are used for them (`--skin` defaults to the
  one in their video.json). Ask before `--rerender`: it can take a long time.
  post.json's `render` says what made the video (`version`, `commit`, `look`,
  input hashes) and `source` how (`replay`, `template`, `args`).
- `osr-render --version`: release and commit, e.g. `0.2.0 (fb91eb32f)`.

## Rules

- `out/` holds only videos the user asked for. Test renders and PNGs go to
  `debug/`.
- Never delete or move the user's replays, skins (`.osk`) or files in
  `~/.config/osr-render/`.

## Upload a private YouTube Short

```sh
osr-render --json auth youtube --check
osr-render auth youtube
osr-render --json publish youtube out/<play>/youtube-short/
osr-render --json publish youtube --cover-only out/<play>/youtube-short/
osr-render publish youtube --dry-run out/<play>/youtube-video/   # print title, description, tags; no upload
osr-render --json publish youtube --update-text out/<play>/youtube-video/  # rewrite an uploaded video's text
osr-render --json yt-short <replay>.osr        # out/<play>/youtube-short/
osr-render --json video <replay>.osr           # out/<play>/youtube-video/, 16:9 full play
osr-render --json all <replay>.osr             # short + yt-short + video in a row
osr-render --json publish youtube out/<play>/youtube-short/ out/<play>/youtube-video/
```

- Templates per replay: `short` (TikTok: hook, intro, result screen),
  `yt-short` (YouTube Short), `video` (normal YouTube video); `all` makes
  the three (no `-o`/`--preset`). Render flags (`--skin`, ...) apply to all.
- `yt-short`: `yt-short` preset (9:16, 8x blur, no intro, no result
  screen, `[edit] transitions`, `hook_text`, `safe_area = "youtube"`), the best stretch of at most 58 s
  (`--max-seconds` overrides; YouTube blocks a claimed Short over a
  minute), zoom-and-flash cut in with a whoosh, the play's pp, accuracy,
  FC/misses, mods and stars in big text for the first ~2 s, push-in fade to black with
  a rising swell, music faded. `cover.jpg` is a portrait score card drawn from the play and beatmap artwork.
- **Test one before a batch**: render and upload ONE video, let the user
  check it, then the rest, spread over days.
- **Daily caps (rolling 24 h, from the ledgers):** YouTube 10 per channel
  (counts Studio and app uploads too), TikTok 5 inbox drafts. `publish`
  refuses before calling the API (exit 1, "next slot in XhYYm"); `--force`
  does not lift it. Plan batches as at most 10 YouTube + 5 TikTok a day;
  a play's Short and video are 2 YouTube uploads. TikTok over the cap: the
  user can post the mp4 from the TikTok app (not limited).
- `video` = the full play as a normal YouTube video: `final` preset (16:9
  1080p60), intro and result screen, no hook, no cut; writes `video.mp4`,
  `video.jpg` (16:9 play card, used as the thumbnail), `video.json`,
  `caption.txt`, `post.json` (`"format": "long"`). Every render flag works.
  `publish youtube` on it: no `#Shorts`, URL `watch?v=`.
- Upload text comes from the folder's `video.json` and `config.toml` ›
  `[youtube]` (every key optional). Defaults, in the user's style: title
  `{title} {emoji} +{mods} {pp}pp` in lower case except the mods (e.g.
  `santa san (cut ver.) 🎅 +DTHD 325pp`; `title_emoji` maps a song word to
  an emoji); description = player link, map link, skin, `website` and
  `contact` (lines drop while unset), the osr-render link, then hashtags
  (`hashtags`, `mod_hashtags`, `song_hashtags`, `#fullcombo` on an FC,
  `#Shorts` first on a Short, at most 15). Search tags: `tags`, `mod_tags`,
  `fc_tags` (500 characters). Extra placeholders: `emoji`, `skin`,
  `country`, `player_url`, `beatmap_url`, `score_url`, `played_on`,
  `website`, `contact`, `hashtags`. Check with `--dry-run` before uploading.
- `--update-text` rewrites an uploaded video's title, description and tags
  (the thumbnail and privacy stay). It needs the editing permission: a
  login from before 0.2.1 only uploads, so run `auth youtube` once more.

- Use a YouTube channel and a Google Cloud **Desktop app** OAuth client with
  YouTube Data API v3 enabled and the `youtube.upload` scope. Collect
  `YOUTUBE_CLIENT_ID` and `YOUTUBE_CLIENT_SECRET` with the private secret
  tool and save them to `credentials.env`.
- Browser login uses a loopback callback and waits up to five minutes.
  `--no-open` prints a local link for manual sign-in. `--check` reports
  the cached login without network access.
- Pass one or more short folders with `video.mp4` and `post.json`. Use
  vertical videos up to three minutes long. The hook becomes the title.
  The description includes the caption, available map and score URLs, and
  hashtags with `#Shorts` first.
- Uploads are private. Return the video ID and URL to the user for review
  in YouTube Studio. The `youtube` record and ledger track the upload.
  After the upload, `cover.jpg` becomes the thumbnail (`--no-cover` skips
  it); `--cover-only` sets it on a folder's already uploaded video. A
  thumbnail failure does not fail the upload: it shows as `cover_error`
  (custom thumbnails need a phone-verified channel).
  Use `--force` for a deliberate re-upload. Exit 2 means setup or input
  is missing. Exit 3 means login or upload failed.
- Errors carry Google's reason. `youtubeSignupRequired`: the signed-in
  account has no channel; the user creates one (or runs `auth youtube`
  with an account that has one). `access_denied` at login: the account is
  not a test user of the Cloud project.
