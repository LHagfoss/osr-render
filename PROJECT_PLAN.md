# PROJECT_PLAN.md

`osr-render`: a headless osu!standard replay renderer and an agent-friendly
CLI. Give it an `.osr`; it fetches the map, renders on the GPU with `wgpu`
(Metal) and encodes with `h264_videotoolbox`. Presets set the look (skin,
quality, HUD, blur), so an agent can be told "render this replay with the
`final` preset".

## Where things live

| What | Where | Git |
|------|-------|-----|
| Config, presets, osu! API credentials | `~/.config/osr-render/` (`config.toml`, `presets/*.toml`, `credentials.toml` mode 0600) | n/a |
| Rendered videos, thumbnails, sidecar JSON | `out/` in this repo | ignored |
| Debug frames, test renders, logs | `debug/` in this repo | ignored |
| Downloaded maps (`.osu`, extracted `.osz`) | `cache/` in this repo | ignored |
| Imported skins | `skins/<name>/` in this repo | ignored |
| Built-in fallback skin | `assets/default-skin/` | tracked |
| Test files | `assets/test/` | ignored |
| Agent skill source | `skill/SKILL.md`, symlinked to `~/.agents/skills/osr-render` | tracked |

The repo path is found from the binary's location or `OSR_RENDER_HOME`, so
the CLI works from any working directory (agents start threads anywhere).

## Map fetching (live, osu! API v2)

A replay stores only the beatmap's MD5 hash. Lazer exports are named
`solo-replay-osu_<beatmapId>_<scoreId>.osr`, which also gives the IDs.

1. **Lookup:** `GET /api/v2/beatmaps/lookup?checksum=<md5>` → beatmap ID,
   beatmapset ID, artist, title, difficulty name, mapper, stars, status.
   Auth: OAuth client-credentials grant (`scope=public`). The user creates an
   OAuth app at osu.ppy.sh → Settings → OAuth; a browser login does not carry
   over to a CLI. Without credentials, fall back to the beatmap ID in the
   filename.
2. **`.osu` file** (the difficulty: timing, hit objects, CS/AR/OD):
   `https://osu.ppy.sh/osu/<beatmapId>`. Check its MD5 against the replay; a
   mismatch means the map was updated since the play, so warn loudly.
3. **`.osz`** (the whole beatmapset zip with audio and background): the
   official download needs a logged-in user session, not client credentials,
   so use a public mirror with a fallback chain (pick and verify at M3;
   candidates catboy.best, nerinyan, osu.direct). Extract to
   `cache/sets/<beatmapsetId>/`.
4. **Score info (optional):** `GET /api/v2/scores/<scoreId>` for pp, rank
   and player avatar, for the HUD, title and sidecar JSON.

Everything is cached by ID/hash; `--offline` uses only the cache.

## CLI (agent-first)

Never prompts. Every command takes `--json` (one JSON object on stdout,
human logs on stderr); `render` streams JSON-lines progress. Exit codes:
0 ok, 1 usage, 2 missing input/map, 3 network/API, 4 GPU/ffmpeg.

```
osr-render render <replay.osr>... [--preset final] [--skin name]
    [--set key=value]... [--start 1:23 --end 1:45 | --around-miss]
    [--output path] [--beatmap map.osu --audio audio.mp3] [--offline] [--json]
osr-render inspect <replay.osr> [--json]     # player, map, mods, acc, misses, length
osr-render fetch <replay.osr | beatmap-id>   # warm the cache
osr-render preset list | show <name> | save <name> [--from name] [--set k=v]...
osr-render skin add <name> <file.osk | dir> | list
osr-render auth set                          # writes credentials.toml from env vars
osr-render doctor                            # ffmpeg, videotoolbox, GPU, API auth, dirs
```

Batch: several replays (or a glob) render one after another, each its own
file, with a summary at the end. A failure on one does not stop the rest.

## Presets

TOML in `~/.config/osr-render/presets/`. Resolution order: built-in defaults
→ `config.toml` → preset chain (`extends`) → `--skin` → `--set`.

```toml
# ~/.config/osr-render/presets/final.toml
extends = "default"

[video]
width = 1920
height = 1080
fps = 60
blur_samples = 8
bitrate = "20M"

[look]
skin = "whitecat"        # name in skins/
cursor_scale = 1.0
cursor_trail = true
background_dim = 0.8
hide_hidden_fade = false # visual-only override

[hud]
combo = true
accuracy = true

[audio]
music_volume = 0.8
hitsound_volume = 0.6

[output]
name = "{player} - {artist} - {title} [{diff}] {mods}"
thumbnail = true
```

Built-in tiers: `preview` (720p30, no blur, fast), `default`
(1080p60, no blur), `final` (1080p60, 8× blur). Gameplay mods (HR, DT, EZ,
HT, HD) always come from the replay; presets only change visuals, because
overriding gameplay mods would desync the cursor.

## Rendering pipeline

```
fetch ──► parser ──► sim ──► render ──► encode
osu! API   .osu/.osr  t → DrawList  DrawList → RGBA  RGBA → ffmpeg stdin
```

Per output frame `i`: `t = start + i · 1000 / fps` in map time. With blur,
`blur_samples` sub-times across the frame interval are rendered and averaged.

### `src/fetch/`
`api.rs` (OAuth token cached until expiry, lookup, score), `download.rs`
(`.osu`, mirror chain for `.osz`, zip extract), `cache.rs`.

### `src/config/`
`paths.rs` (repo home, config dir), `preset.rs` (load, `extends`, merge,
`--set` dotted keys), `skins.rs` (import `.osk` = zip, list).

### `src/parser/`
- `beatmap.rs`: `rosu-map` → plain `Beatmap { objects, timing, cs, ar, od,
  hp, slider_multiplier, tick_rate, audio_lead_in, stack_leniency,
  audio_file, background }`.
- `replay.rs`: `rosu-replay` → `Replay { player, mods, counts, max_combo,
  frames: Vec<Frame { t, x, y, keys }> }`. Delta → absolute times, drop the
  `-12345` seed frame and warm-up frames. Verify lazer exports parse (they
  may carry lazer-only mods).
- `mods.rs`: HR (CS×1.3, AR/OD×1.4 capped at 10, flip y → `384 − y`),
  EZ (×0.5), DT/NC rate 1.5, HT 0.75.

### `src/sim/`
- `playfield.rs`: 512×384 → output pixels. Playfield height = 0.8·H, so at
  1080p scale 2.25 → 1152×864 centred, plus stable's small downward shift
  (decided in M1, logged).
- `difficulty.rs`: radius `54.4 − 4.48·CS`; preempt `AR<5: 1200 +
  600·(5−AR)/5`, `AR>5: 1200 − 750·(AR−5)/5`; fade-in `AR<5: 800 +
  400·(5−AR)/5`, `AR>5: 800 − 500·(AR−5)/5`; approach scale 4 → 1.
- `stacking.rs`: stable stacking, `−r/10` offset per level.
- `slider.rs`: curve from `rosu-map`, cached arc-length table, ball
  position with repeats, ticks, reverse arrows.
- `cursor.rs`: interpolated position; trail of fading samples.
- `judge.rs`: hit/miss from key presses and timing windows (OD) for
  circles, slider heads/ticks/ends and spinners. Drives hit fades,
  300/100/50/miss popups, the HUD and hit sounds. The final accuracy must
  match the replay header's counts; a mismatch is a judging bug.
- `frame.rs`: `fn draw_list(t) -> DrawList`.

### `src/render/`
`device.rs` (Metal, high-performance adapter, no surface), `target.rs`
(`Rgba8Unorm` target, `Rgba16Float` blur accumulator), `sprites.rs` (one
instanced quad pipeline over a texture atlas), `skin.rs` (skin elements,
@2x preferred, procedural fallback), `slider_body.rs` (R8 mask with max
blending, then shade and composite), `text.rs` (skin `default-0..9`,
`score-*` digits for combo and accuracy), `blur.rs`, `readback.rs` (ring of
3 staging buffers so the GPU never waits on ffmpeg).

### `src/audio/`
`hitsounds.rs`: from judged hits plus timing-point sample sets, mix skin or
beatmap samples (normal/soft/drum × hitnormal/whistle/finish/clap) into a
PCM track. `mix.rs`: music (offset, DT/HT `atempo`) + hit sounds → one WAV
for ffmpeg. Hit sounds need the `.wav`/`.ogg` decoding crate chosen in M5.

### `src/encode/`
`ffmpeg.rs`: `ffmpeg -y -f rawvideo -pix_fmt rgba -s WxH -r FPS -i -
-i audio.wav -c:v h264_videotoolbox -b:v <bitrate> -pix_fmt yuv420p -c:a aac
-b:a 192k -shortest -movflags +faststart out.mp4`, writer thread with a
bounded channel. `probe.rs`: check `h264_videotoolbox`, fall back to
`libx264`. `thumbnail.rs`: one frame as PNG.

## Milestones

### M1: parsers, map fetch, one debug frame
- [x] `clap` skeleton with `render`, `inspect`, `doctor`.
- [x] Parse the replays in `~/Downloads` (copied to `assets/test/`).
- [x] Fetch the `.osu` by the beatmap ID in the filename (no auth needed);
      check MD5.
- [x] `inspect` prints player, map, mods, counts, accuracy, length.
- [x] `sim::playfield` + `sim::difficulty` with table tests.
- [x] Headless wgpu on Metal: circles, approach circles, cursor at a
      mid-map time → `debug/debug_frame.png`.

**Verify:** `cargo test` passes; `inspect --json` is correct for all 5
replays; the PNG shows the centred 1152×864 playfield with the cursor near
the object due at that time; adapter logs `Metal`.

### M2: video pipe with circles, cursor, trail
- [x] videotoolbox probe with fallback; frame loop, triple-buffered
      readback, writer thread.
- [x] Combo numbers, fades, stacking, cursor trail; sliders as heads only.
- [x] JSON-lines progress (frame, fps, realtime ×).

**Verify:** `ffprobe` shows h264 1920×1080 60 fps at the map's length;
cursor follows circles; speed logged in `PROGRESS.md`.

### M3: sliders, spinners, blur, music, skins
- [x] Slider bodies, ball, reverse arrows, snaking.
- [x] Slider ticks (done with judging; lazer `SliderEventGenerator` port).
- [x] Spinners (simple ring).
- [x] `--blur-samples`.
- [x] `.osz` via mirror; music mux with offset and DT/HT rate; background
      image with dim.
- [x] Skin loading (done in M4 with the skin library; the procedural SDF look
      is the fallback for missing textures and `skin = "none"`).

**Verify:** cursor-on-circle moments land on the beat at 3 checked
timestamps; DT replay stays in sync to the end; blur visibly smooths fast
movement.

### M4: product: presets, skins, batch, agents
- [x] Config dir, presets with `extends`, built-in tiers, mod → preset map.
      (`--set key=value` not done; every preset field has a flag instead.)
- [x] Skin elements as textured sprites (hitcircle, overlay, approachcircle,
      cursor, cursortrail, sliderb, reversearrow, default-0..9).
- [x] `skin add/list` (import `.osk`).
- [x] osu! API v2 auth, checksum lookup, score info; `auth status`,
      `--offline`. (Credentials via `credentials.env`, no `auth set`.)
- [x] Sidecar JSON (`<name>.json`). (Batch rendering done: `batch`; name
      template not needed so far.)
- [x] `skill/SKILL.md`. Symlink: not wanted (agents use it inside this repo).

**Verify:** a fresh RustCode thread told only "render
~/Downloads/<replay>.osr with the preview preset" finds the skill and
produces the video in `out/` without help.

### M5: judging, HUD, hit sounds, clips, thumbnails
- [x] `sim::judge` matching the replay's 300/100/50/miss counts (4 of 5 exact;
      Bravely You is one 300/100 off on a 1 ms window edge).
- [x] HUD: combo, live accuracy, live pp (rosu-pp); 300/100/50/miss popups.
- [x] Hit sounds mixed into the audio track.
- [x] Clips: `--start/--end`, `--around-miss [s]` (one clip per miss/combo
      break, nearby merged).
- [x] Thumbnail: `<name>.jpg` 1280×720 drawn on the CPU (background, avatar,
      map, mods, acc, misses, rank, official pp) instead of a video frame.

**Verify:** judged counts equal the replay header for all test replays;
hit sounds line up with clicks; a 20 s clip renders with correct audio.

### Final
- [x] `cargo test`, `cargo clippy -D warnings` clean.
- [x] Full render of every test replay; speeds logged.

### M6: TikTok shorts (9:16 + posting)
Goal: you play, pick a score, and an agent prepares a TikTok-ready video;
you approve it and it lands in your TikTok drafts. Decisions (2026-12-07):
TikTok only; the agent prepares and you approve every post; the trigger is
your pick (no auto-watch); full map unless it is longer than the account's
`max_video_post_duration_sec`, then cut to the best window; music is decided
per map (no audio tricks to dodge copyright detection: use Featured Artist
maps or hitsounds-only plus an in-app TikTok sound); face cam wanted.

- [x] S1 Layout per aspect ratio: `src/sim/layout.rs` (`Layout::new(w, h)`).
      16:9 is the classic layout (pixel-identical); 9:16 fits the playfield to
      the width, map info and score in the top band, hit error / combo /
      counts / keys below, bands outside the playfield darkened.
- [x] S1b Choose the ratio: `--aspect 16:9|9:16` and `[video] aspect`;
      built-in `tiktok` preset (1080×1920, 60 fps). Update `skill/SKILL.md`.
- [x] S2 Tall cards: intro, result screen and the avatar badge redrawn for
      9:16 in `src/thumbnail/` (today they are 16:9 bitmaps scaled to the
      height, cropped at the sides).
- [x] S3 9:16 polish: faint playfield edge, mods + stars in the top band,
      title truncated beside the score, `--debug-frame` safe-zone overlay
      (TikTok covers ~top 7%, bottom ~20%, a right-hand button column).
- [x] S4 Face cam: `--facecam <video>` in a 4:3 box (9:16: top-left, from
      under TikTok's tabs to above the playfield's circles, map info moved
      right of it; 16:9: left of the playfield), overlaid by ffmpeg; synced
      by cross-correlating onset envelopes of the cam audio and the song,
      `--facecam-offset <s>` to skip the match.
- [x] S5 `short` command: `out/shorts/<score_id>/` with the 9:16 video, a
      tall cover JPG, `caption.txt` (title, diff, mods, acc, pp, hashtags)
      and `post.json`.
- [x] S5b Highlights: `src/sim/highlight.rs` picks the window with the
      steepest live-pp climb (misses lower it), the finish preferred;
      `--max-seconds` cuts a longer video to it, `--hook` opens with 1 s of
      the frozen result screen. `short` uses 600 s and a 1 s hook.
- [ ] S6 TikTok upload: own TikTok developer app, OAuth token via `config/`
      (secret prompt, never printed), `publish tiktok <folder>` uploads to
      drafts; a ledger in `cache/` prevents double posts. Unaudited apps can
      only post privately, so drafts are the default.

**Verify:** a 9:16 render of a test replay where nothing important sits in
TikTok's covered areas (checked by eye on debug PNGs); 16:9 debug frames are
pixel-identical before and after; `publish` uploads one draft and refuses a
second upload of the same score.

## Performance targets (Apple Silicon)
- 1080p60, no blur: ≥ 300 FPS render, encode-bound (> 5× realtime).
- 1080p60, 8× blur: ≥ 60 FPS (≥ 1× realtime).

## Out of scope
Other modes (taiko, catch, mania), storyboards, background video, pp
calculation of our own (we use the API's), cursor dance.
