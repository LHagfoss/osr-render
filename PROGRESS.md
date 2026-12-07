# PROGRESS.md

Read this first every session. Update it at the end of every milestone or
session (see `AGENTS.md` › Session start and end).

## Status

**Phase:** 2. M6 (TikTok shorts, 9:16) in progress on `proto/aspect-layouts` (S1–S5b done). M1–M3 done; most of M4 and M5 done (2026-12-07): skins, presets,
batch, judging, HUD (combo/accuracy/pp), judgement popups, hitsounds, slider
ticks, agent skill. Advanced HUD (2026-12-07): lazer score, rolling numbers,
key overlay, hit error bar + UR, animated result screen, background blur +
parallax. osu! API (2026-12-07): beatmap lookup by hash, score info,
`auth status`. Sidecar JSON, thumbnails and `--around-miss` clips
(2026-12-07). M1–M5 feature work is done.

## What works

Commands (all take `--json`; `render`/`batch` stream JSON-lines progress):

- `osr-render render <osr>`: picks a preset (`--preset`, else
  `config.toml` `[mod_presets]` by replay mod, else `default_preset`), loads
  the skin, judges the replay, mixes hitsounds, renders to
  `out/{player} - {artist} - {title} [{diff}] +{mods}.mp4`. Every preset field
  has a flag override (see `skill/SKILL.md`). `--debug-frame` writes a PNG to
  `debug/`.
- `osr-render batch <osr>...`: one JSON result line per replay.
- `osr-render preset list|show <name>`; presets in
  `~/.config/osr-render/presets/` (user has `nomod` = Aristia, `dt` = Rafis
  HDDT; `config.toml` maps DT/NC → `dt`, default `nomod`). Built-ins:
  `preview`, `default`, `final`.
- `osr-render skin list|add <osk> --name`; skins in `skins/` (`aristia`,
  `rafis-hddt` installed).
- `osr-render inspect <osr>`: header info plus `simulated` (our judging, acc,
  pp, `matches_header`). Judged counts equal the header on 4 of 5 test
  replays; Bravely You is one 300/100 off (press exactly on the window edge;
  replay frame times are rounded to 1 ms, so it cannot be decided).
- `osr-render fetch <osr>`, `osr-render doctor`.

Rendering: skin textures (hitcircle/overlay/sliderstartcircle, approach,
default-N with HitCircleOverlap, sliderb rotated along travel, follow circle
while tracking, reversearrow rotated, sliderscorepoint ticks, cursor +
cursortrail (dense long trail) + cursormiddle, hit0/50/100/300 popups,
spinner-circle/approachcircle), skin.ini colours (combo, SliderBorder,
SliderTrackOverride), lazer-style translucent slider body gradient. Hit
circles burst on the real hit time, fade on miss. HUD (Arial Rounded Bold,
numbers roll like an odometer): combo bottom-left; lazer score, accuracy, pp
top-right; key overlay right (rounded key lines, presses that stretch while held, counts); avatar + name top-left; live skin rank icon by the accuracy; 300/100/50/miss row bottom-right; hit error bar
with UR bottom-centre; 7 s animated result screen with official header
numbers (`--debug-frame result:2500` to check it). Background blurred (CPU,
once) with cursor parallax. Playfield border removed.
Built-in SDF look is the fallback (`skin = "none"`).

Audio: music (DT/HT `atempo`) + a hitsound track mixed in Rust (beatmap
custom samples → skin samples; ticks, repeats, tails only when tracked;
combobreak at ≥20 combo) and `amix` + `alimiter` in ffmpeg.

Checks: `cargo test` (41 tests), clippy `-D warnings`, `cargo fmt --check`
all clean.

Live rank icon verified with `cargo run --release -- render assets/test/solo-replay-osu_2327792_4190625453.osr --preset default --skin aristia --debug-frame 30000 --output debug/live-rank-icon.png`. Inspected the S icon beside 98.56% accuracy. Formatting and Clippy pass, with 54 tests passed and one ignored.

## Shorts (M6, in progress)

- 9:16 layout works for gameplay: playfield fitted to the width, map title
  block and score/acc/pp in the top band, hit error, combo, 300/100/50/miss
  and keys below, bands outside the playfield darkened (60%, soft edge).
  Proof: `OSR_RENDER_HOME=<repo> target/release/osr-render --json render
  assets/test/solo-replay-osu_2327792_4190625453.osr --preset default --skin
  aristia --width 1080 --height 1920 --debug-frame 30000 --output
  debug/ratio/vertical-dim.png` (inspected). The same frame at 1920×1080 is
  pixel-identical to the build before the change.
- `--preset tiktok` and `--aspect 16:9|9:16` work. Proof (release build,
  `OSR_RENDER_HOME=<repo>`): `--preset tiktok --start 28000 --end 32000`
  wrote `debug/ratio/tiktok-clip.mp4`, ffprobe: h264 1080×1920 + AAC
  (2.67 s: the replay is DT); `--preset preview --aspect 9:16` gives
  720×1280; `--aspect 4:3` exits 1 with the supported list.
- 9:16 intro, result screen and player badge work (S2): `src/thumbnail/card.rs`
  › `portrait_pos`. Full proof render: `--preset tiktok --skin aristia
  --no-sidecar --no-thumbnail -o debug/ratio/tiktok-full.mp4` on the
  Shuriken School test replay: 2,510 frames, 4.07x realtime, ffprobe h264
  1080×1920 + AAC 41.8 s; frames at 2 s (intro), 33 s (gameplay) and 40 s
  (result) inspected. 16:9 intro/result frames are pixel-identical to the
  build before.
- S3: the top band shows title, artist, `[diff]  7.91*  +DTHD` and mapper,
  each cut with "..." before the score column (`text::fit`); counts, keys
  and the intro end left of TikTok's button column. `--safe-zones` with
  `--debug-frame` tints TikTok's covered areas. Proof: `--preset tiktok
  --skin aristia --safe-zones --debug-frame mid|intro:3000|result:5000` on
  the Say Goodbye test replay (`debug/ratio/s3-*.png`, inspected: no text
  in a red area). 16:9 gameplay, intro and result frames still
  pixel-identical to the build before M6.
- S5 `short` works: `osr-render --json short <osr> --skin aristia -o
  debug/shorts-test/say-goodbye` on the Say Goodbye test replay wrote
  video.mp4 (h264 1080×1920 + AAC, 56.9 s, 4.05x realtime), video.json,
  cover.jpg (1080×1920, result screen, inspected), caption.txt and post.json.
  A folder with `"status": "posted"` is refused before rendering;
  `--around-miss`/`--debug-frame` exit 1.
- S5b highlights and hook work: `osr-render --json short <osr>
  --max-seconds 30 -o debug/shorts-test/cut30` on the Say Goodbye replay
  gave exactly 30.0 s: 1 s frozen result screen (audio -52 dB), then map
  7.7-51.2 s (stops at the 380 pp peak, before the late misses);
  `--max-seconds 45` → 45.0 s ending on the finish with the result screen
  (`cut45`, frames inspected); `--max-seconds 9` exits 1. Uncut `short`
  is 57.9 s (hook + intro + play + result). 16:9 gameplay, intro and result
  frames pixel-identical to the S5 build.
- S4 face cam works: `osr-render --json short <osr> --skin aristia
  --facecam debug/facecam-test/cam-hard.mp4 -o debug/facecam-test/short`
  (synthetic cam: test pattern, song at DT speed from 8.25 s, low-passed,
  echoed, under pink noise) synced to offset 8.255 s (match 1.8; the right
  song with no noise scores 1.6, a wrong song or noise 1.05, threshold
  1.25) and rendered 57.9 s at 4.57x realtime; a clock cam shows cam time
  28 s at video 0 with `--start 30000` (expected 28.26). Frames inspected
  (`short-30s.png`, `slots.png`, `slot-land-small.png`). 16:9 frames without
  a cam pixel-identical to S5.
- Known 9:16 limits: the playfield's right edge runs under TikTok's
  (see-through) button column; shrinking it was judged worse. on low-CS maps (big circles) a circle on the playfield's
  bottom edge can still touch the UR label (the room left is 40 osu! px); the
  result card's map title is cut with "..." at 830 logical px. A faint line shows at the top
  edge of the dim fade (12 flat strips); fix with more strips or in the
  shader if it shows in video.

## What is broken / unknown

- Audio/video sync is correct by construction but still not confirmed by ear
  (user said it's "SUPER smooth"; no sync complaint so far).
- Judging vs header on 9 replays: 6 exact; Override +6 300s/−6 100s,
  Rockefeller +2/−2, Bravely You +1/−1 (misses and 50s always exact). Not
  explained by window-edge rounding alone (Override has only 3 presses at
  exactly 32 ms); suspect note-lock or which object a press goes to. Debug
  next: per-object comparison against a lazer replay of the same score.
- Max combo is 1 higher than the header on 3 replays (likely one slider tail
  we count as tracked that lazer did not).
- NC renders like DT (no pitch shift). No slider-slide/spinner-spin loops.
- Skin textures are sampled without mipmaps (fine at 1080p; may alias at 720p).
- Spinner rotation follows the cursor angle, not the accumulated spin.
- Live score is up to 1.7% above the official one on replays with slider-end
  misses (our tail judging is too lenient; see Decisions log).
- HUD font is Arial Rounded Bold from the system (not skinnable by design: user wants
  a minimal HUD, skin for everything else).

## Exact next step

M6 (TikTok shorts, see `PROJECT_PLAN.md` › M6) is the active milestone.
S1–S5b are done. Next, S6 (TikTok upload): a new `src/fetch/tiktok.rs`
(Content Posting API, the only network code besides the osu! API) with
OAuth through `src/config/` (token stored like `credentials.toml`, secret
asked for, never printed), `publish tiktok <folder>` in `src/main.rs`
uploading `video.mp4` to drafts and setting `post.json` to `"posted"`, a
ledger in `cache/` against double posts, and `short.rs` › `MAX_SECONDS`
from the API's `max_video_post_duration_sec`. Needs the user's TikTok
developer app first (client key/secret).
Before S6, a real face cam recording from the user would be worth a test:
the sync is only proven on synthetic cams.

Older optional polish:
1. Slider-tail judging is more lenient than lazer (live score up to +1.7%):
   `src/sim/judge.rs` › `judge`, tail check.
2. The rank letter on the result screen is a bitmap layer, so it is grown in
   from 0.55x rather than shrunk from large; if a "slam" from big is wanted,
   draw that layer at 1.6x scale in `src/thumbnail/card.rs` › `build`.
Check a render: `osr-render render <osr>` writes `.mp4`, `.json`, `.jpg` in
`out/`; `--around-miss 2 -o debug/x.mp4` writes clips to `debug/`.

## Decisions log

- 2026-12-07: Aspect ratios are hand-placed per ratio in `sim::layout::Layout` (not computed from one formula): portrait when height > width. Portrait scale: playfield = width / 576 (512 osu! px + circle room), HUD `ui` = width / 640, playfield centred at 45% of the height so the bottom ~20% (TikTok caption) stays free.
- 2026-12-07: `[video] aspect` fixes the shape and takes the size from the shorter of width/height (`16:9` at 1080 → 1920×1080, `9:16` → 1080×1920; even sizes for H.264). Unset keeps width × height as given, so old presets and explicit sizes behave as before. Only ratios with a hand-made layout are accepted (`preset::ASPECTS`).
- 2026-12-07: 9:16 cards keep the 16:9 layer bitmaps and only move them (`card::portrait_pos`): result layers drawn at width/1000 (widest layer, Row, is 900), intro at width/1200 (layers are 1112 wide). Slide-in distances use `min(w, h) / 720` so 16:9 is unchanged. Playfield centre moved to 43% of the height and stat rows start 40 osu! px below it so edge circles clear the hit error bar.
- 2026-12-07: `short` lives in `src/short.rs` (job.rs is near the 800-line limit). Cover = the video's frame 2.5 s before the end (4.5 s into the 7 s result screen: all layers in, before the fade), grabbed by `encode::frame_at` (ffmpeg stays in `encode/`). Caption line 1 is the hook (`title [diff] +mods | acc% FC/N misses pp`), official pp preferred; a 0-miss play below map max combo shows `combo/max x` instead of FC.
- 2026-12-07: TikTok covered areas (approximate, `layout::tiktok_covered`): top 7%, bottom 20%, right 13% from 40% to 80% of the height (`BUTTONS_X` = 0.87). HUD stats and the intro end before `BUTTONS_X`; the playfield may run under the buttons. No playfield edge line: the outside dim already shows the edge. The HUD font is ASCII only, so stars show as `7.91*` (osu! community notation) and cut text ends in "...".
- 2026-12-07: Portrait outside-dim ends one circle radius past the playfield plus a 48·ui feather, so circles on the border stay bright; it fades with `intro_hud_alpha`.
- 2026-12-07: TikTok Content Posting API: unaudited clients can only post privately (max 5 users / 24 h), so `publish` uploads to drafts and the user posts from the app. Highlights only cut a map when it is longer than the account's `max_video_post_duration_sec`.

- Live HUD grades use the skin’s `ranking-*-small` textures to preserve the artwork and silver variants. Missing textures fall back to a colored grade letter.

- 2026-12-07: PRs targeting main run formatting, type checking and Clippy on
  macOS in `.github/workflows/rust.yml`. Run tests and release renders locally
  as documented in `CONTRIBUTING.md`.

- 2026-12-07: The local mrekk MP4 had a −90° display matrix. Cleared it with
  `ffmpeg -display_rotation:v:0 0 -i input.mp4 -map 0 -c copy -movflags +faststart output.mp4`.
  `ffprobe` confirmed upright 1920×1080 playback with no rotation matrix, and
  FFmpeg stream hashes matched for video and audio. A fresh two-second
  render with `--start 99 --end 101` had no rotation matrix. The README WebP was upright.

- 2026-12-07: HUD avatar + name is a `Part::Badge` layer in the result card's overlay texture (the GPU has no other way to show the avatar), so the overlay is now always built. Key presses are anchored at their press time (left edge) and stretch to the key while held; centring them made new presses sit still until release (looked frozen). Cursor trail = separate sprites on a fixed 4 ms grid fading over 80 ms, like osu!'s per-frame trail; the old dense 1.5 ms ribbon looked too smooth and the grid keeps motion blur from smearing it.
- 2026-12-07: UI font is Nunito (OFL, rounded; fontsource pinned 5.3.1): HUD 600, card body 500 and heavy 700, replacing Inter at the user's request for a rounder, thinner look. The key overlay draws at the HUD time (no motion blur) so its counts never smear; tapping BPM was removed.
- 2026-12-07: Star rating on the card/sidecar comes from osu!'s `POST /beatmaps/{id}/attributes` (mods as objects, `speed_change` for custom rates; cached in `cache/api/attributes/`): rosu-pp 4.0.1 gives 10.20 vs osu!'s 10.40 on flameflower [Fatal (old)]. Lazer writes an empty mod list as "NM"; the parser maps it to "" so no fake NM icon or `+NM` filename. A hit that force-misses earlier circles emits the misses before the hit (same timestamp, stable sort), else max combo is one too high (mrekk flameflower: 588 vs 587).
- 2026-12-07: Thumbnail is drawn on the CPU (fontdue + `image`), not a video frame: a frame needs the GPU and the HUD-free gameplay frame says little. It shows osu!'s official pp when the API has it (rosu-pp today gives e.g. 375 vs 393 for Override). Sidecar/thumbnail names are `<video stem>.json/.jpg` built by string, not `with_extension` (titles like "Sped Up Ver.)" contain dots). Cached avatars have no extension, so decode with `ImageReader::with_guessed_format`. Miss clips = `Judgements::miss_times` (object misses + combo drops), ±N real seconds (×clock rate in map time), merged, clamped before the result screen.

- 2026-12-07: osu! API: client credentials grant (scope public), token cached in `cache/api/token.json` until expiry. Credentials live in git-ignored `credentials.env` (repo root, because RustCode `request_secret` only writes inside the workspace; `~/.config/osr-render/credentials.env` also read) or env vars. Beatmap lookup order: `--beatmap` → `cache/api/beatmaps/<md5>.json` → `/beatmaps/lookup?checksum=` → mirrors `osu.direct|catboy.best /api/v2/md5/<md5>` (no key; catboy needs a User-Agent) → the score's beatmap → filename ID. Score from lazer `online_id` (else filename) via `/scores/<id>` with `x-api-version: 20240529`; it already embeds `user`, `beatmap` and `beatmapset`, so one request gives everything. Lookup failures only warn.

- 2026-12-07: Live score = lazer ScoreProcessor: (500k·acc·comboProgress + 500k·acc⁵·accProgress)·mods, comboProgress = Σ base(max)·√combo / perfect-play sum. Mod multipliers: scores set before 2026-05-28 use OsuScoreMultiplierCalculatorV1 (HD 1.06, DT 1.10), later ones V2 (HD 1.04, DT 1.23). The header's `total_score_without_mods` ratio is NOT the play's multiplier (it gives V2 even for old scores). Shuriken School matches the header exactly; others are within +1.7% (our slider-tail judging is more lenient than lazer: e.g. Say Goodbye lazer has 2 tail misses we don't).
- 2026-12-07: Result screen shows the header's official numbers (score, counts, combo, rank) and lazer accuracy from `lazer_score_info.statistics`; pp via `rosu_pp::Performance` with those counts. The live HUD uses our simulation, so its last value can differ slightly.
- 2026-12-07: UI font = Arial Rounded Bold (system), full printable ASCII in a 16×6 atlas of 160 px cells; `src/font.rs` is shared by the atlas and the layout. Rolling digits are clipped in the shader via GLYPH params.yz (screen-y band ±0.42 h).
- 2026-12-07: Lazer replays only store mouse-button bits, so the key overlay merges K1|M1 and K2|M2 into two lanes.
- 2026-12-07: Background blur is done once on the CPU (`image::imageops::fast_blur`, sigma = px · img_h/1080) in `job::blur_background`; no per-frame cost. Default 15 px.
- 2026-12-07: Parallax follows lazer's ParallaxContainer (offset = -(cursor - centre)·amount, zoom 1+amount) with the cursor smoothed by an exponential average (tau 200 ms, 1 s window, 10 ms steps) so it is a pure function of t and works with motion blur. Default amount 0.03 (lazer uses 0.02; slightly stronger so it is noticeable).
- 2026-12-07: Judgement popups default to 0.7x (`[hud] judgement_size`); background dim default lowered 0.8 → 0.7 now that the background is blurred.
- 2026-12-07: Rafis' dark slider look is the skin itself (`SliderTrackOverride: 0,0,0`, white ring `sliderb`); not a texture bug.
- 2026-12-07: `image` without default features (png, jpeg only) to keep
  build time down.
- 2026-12-07: dev profile compiles dependencies at `opt-level = 3` so debug
  runs of wgpu/image are not painfully slow.
- 2026-12-07: outputs go to `out/` (git-ignored); `assets/test/*` is
  git-ignored apart from its README.
- 2026-12-07: `out/` holds only final videos; debug PNGs, test renders and logs go to `debug/` (user found `out/` cluttered).
- 2026-12-07: renders in `out/`, map cache in `cache/`, skins in `skins/`
  (all in the repo, git-ignored); only config, presets and credentials live
  in `~/.config/osr-render/`.
- 2026-12-07: map data from the osu! API v2 (live) + `osu.ppy.sh/osu/<id>`;
  `.osz` (audio, background) from a mirror because the official download
  needs a user session.
- 2026-12-07: presets change visuals only; gameplay mods always come from
  the replay.
- 2026-12-07: v1 extras: agent skill, batch, quality tiers, clips,
  thumbnails, hit sounds, combo/accuracy HUD.

- 2026-12-07: playfield = height/480 per osu! px, centred, shifted down 8 osu! px
  (stable). 1080p: scale 2.25, origin (384, 126).
- 2026-12-07: HR flips the map (y → 384 − y), never the replay frames.
- 2026-12-07: M1 draws everything with one SDF instanced pipeline (no textures);
  skins arrive in M3 as a textured kind on the same pipeline.
- 2026-12-07: replay frame times are map time (also under DT); verified by sync metric.
- 2026-12-07: lazer mods string/clock rate come from `lazer_score_info` when present.

- 2026-12-07: `.osz` mirror order: osu.direct, beatconnect, catboy, nerinyan
  (catboy returned 403, nerinyan 404 on set 2279697).
- 2026-12-07: slider bodies render opaque into a layer with `frag_depth` =
  distance/radius (Less test), then composite once at the slider's alpha.
- 2026-12-07: missing audio/background is a warning, not a failure; the JSON
  result reports `"audio": null`.
- 2026-12-07: renders are encode-bound; GPU-side YUV conversion would not help
  (NV12 input benchmarked the same as RGBA).

- 2026-12-07: hit windows are lazer's (80/140/200 − 6/8/10·OD, miss 400) with
  `<=`. Current lazer floors and subtracts 0.5 (`OsuHitWindows.cs`), but
  `<=` matched more of these replays: frame times are rounded to 1 ms, so an
  edge press can't be decided.
- 2026-12-07: a missed slider tail does not break combo (lazer `IgnoreMiss`);
  breaking it gave max combo 412 instead of 944 on Life Sux.
- 2026-12-07: note lock is lazer's StartTimeOrdered policy: a later object is
  hittable once the previous head is judged or its time has come; a hit misses
  every earlier unjudged head.
- 2026-12-07: slider tracking is simulated every 1 ms: key held and cursor
  within 1 radius to start, 2.4 radii while tracking; tail judged at
  max(start + duration/2, end − 36 ms).
- 2026-12-07: live pp from rosu-pp 4 `OsuGradualPerformance` (lazer, slider
  acc), one `next()` per object with that object's results.
- 2026-12-07: skin scales: objects at playfield scale · radius/64 per @1x
  pixel; cursor and spinner at height/768; judgements at 0.75 · playfield
  scale; combo digits at 0.8 of the circle.
- 2026-12-07: skin atlas is premultiplied on the CPU; the shader
  un-premultiplies after linear sampling (no dark fringes).
- 2026-12-07: skin combo colours win over the beatmap's unless
  `look.beatmap_colors = true`.
- 2026-12-07: Face cam slot is the top-left corner on 9:16 (from 7.5% of the height to 40 osu! px above the playfield, 4:3, ~328×246 at 1080p): the planned "empty bottom band" does not exist; below the HUD rows is TikTok's caption area. Hidden during the hook (no cam frame for the frozen result).
- 2026-12-07: Face cam sync = onset envelopes (8 kHz mono, high-pass 1.5 kHz, rise in log energy per 10 ms), coarse search at 50 ms over all lags with at least half the song overlapping, the 12 best coarse peaks (1 s apart) refined at 10 ms; confidence = best / second refined peak. A z-score over all lags failed (5.2 on a correct match): a steady beat makes every bar-aligned lag score well. No FFT crate: brute force is ~1 s for a 70 s cam.
- 2026-12-07: Highlights score windows by live-pp climb per ms (gradual pp rises fastest through hard sections and drops at misses; no separate strain pass needed). A finish window is shorter (the result screen shares the budget) and gets +10% of peak pp; open windows must stop at least the result screen's span before the finish, because stopping 1 s short of the end (Say Goodbye at 45 s, late misses) drops the payoff.
- 2026-12-07: The hook is frozen frames before the range (`video::Hook`) at result start + (result − 2.5 s), and `encode::Settings::lead_s` delays the whole mixed audio with one `adelay` at the end of the graph, so music, intro audio and hitsounds stay in sync without touching their own offsets.
- 2026-12-07: hitsound default volume 0.3, music 0.7: at 0.6 the Rafis samples
  were as loud as the music (−15 vs −14 dB mean).
- 2026-12-07: hitsound track is a temp f32 WAV in `cache/tmp/`, deleted after
  the encode (audio, not frames; ~35 MB per 100 s).
- 2026-12-07: Thumbnail uses osu!lazer assets where the licence allows: mod icons (`mod-icon.png` hexagon tinted by `OsuColour.ForModType`, glyph at lerp(black, colour, 0.1), `mod-icon-extender` tab with the speed for a non-default DT/HT rate, sizes from lazer's 80-unit `ModIcon`) from ppy/osu-resources (CC-BY-NC 4.0, downloaded into `cache/`, never committed). Font is Inter (OFL, pinned fontsource 5.2.5) because Torus needs a commercial licence; CJK falls back to Hiragino Sans W6. Judgement colours from `OsuColour.ForHitResult`.
- 2026-12-07: Result screen = the thumbnail card. `thumbnail::layers` draws each `Part` on the CPU at video resolution (logical 1280×720 × height/720, centred), `thumbnail::card` packs them premultiplied into an overlay texture (binding 6, sprite kind OVERLAY), and `sim::result` only animates them. Keeps one design, real fonts (CJK) and lazer mod icons on screen with no GPU text layout.
- 2026-12-07: HUD glyph atlas is a signed distance field (128 px cells, spread 6, rasterized 4× and Felzenszwalb EDT); the shader converts distance to coverage using the sprite's px-per-texel, so text is sharp at any size (the old 115 px coverage atlas blurred when enlarged and aliased when shrunk). Font is Inter Bold (cached by `fetch::inter`), Arial if offline.
- 2026-12-07: HUD counters no longer use an odometer roll: on DT streams the value changes every ~60 ms so digits never settled. Score/acc/pp use `text::smoothed` (exponential approach, τ = 90 real ms, closed form over recent changes), drawn at the output frame time (`Scene::draw_sub` hud_t) so motion blur does not average digits. Key counts, BPM and UR show the current value. Judgement popups run in real ms (800 ms; DT no longer rushes them), base scale 0.6.


## Render speed log

| Date | Map | Res/FPS | Blur | Render FPS | Realtime × | Notes |
|------|-----|---------|------|-----------:|-----------:|-------|
| 2026-12-07 | Shuriken School [Expert] DTHD | 1080p60 | 8x | 242 | 4.03 | 1854 frames, 7.7 s |
| 2026-12-07 | Life Sux [Insane] DTHD | 1080p60 | 8x | 265 | 4.41 | 6246 frames, 23.6 s |
| 2026-12-07 | Say Goodbye [Kuki's Extra] DTHD | 1080p60 | 8x | 249 | 4.15 | 2752 frames, 11.1 s |
| 2026-12-07 | PADORU [Ren's Extra] DTHD | 1080p60 | 8x | 229 | 3.82 | 1379 frames, 6.0 s |
| 2026-12-07 | Bravely You [Fycho's Charlotte] DTHD | 1080p60 | 8x | 259 | 4.31 | 3639 frames, 14.1 s |
| 2026-12-07 | PADORU [Ren's Extra] DTHD | 1080p60 | 1x | 233 | 3.89 | blur costs nothing: encode-bound |
| 2026-12-07 | Shuriken School [Expert] DTHD | 1080p60 | 8x | 234 | 3.90 | preset dt: Rafis skin, HUD, 435 hitsounds |
| 2026-12-07 | Life Sux [Insane] DTHD | 1080p60 | 8x | 263 | 4.39 | preset dt, 1527 hitsounds |
| 2026-12-07 | Say Goodbye [Kuki's Extra] DTHD | 1080p60 | 8x | 246 | 4.10 | preset dt, 638 hitsounds |
| 2026-12-07 | PADORU [Ren's Extra] DTHD | 1080p60 | 8x | 227 | 3.78 | preset dt, 334 hitsounds |
| 2026-12-07 | Bravely You [Fycho's Charlotte] DTHD | 1080p60 | 8x | 255 | 4.25 | preset dt, 815 hitsounds |
| 2026-12-07 | Override [Maruk's Expert] DTHD | 1080p60 | 8x | 262 | 4.37 | preset dt, 1262 hitsounds |
| 2026-12-07 | Mizuoto to Curtain [Lucid] DTHD | 1080p60 | 8x | 241 | 4.01 | preset dt, 470 hitsounds |
| 2026-12-07 | Mono Logic [vickcentry's Insane] DTHD | 1080p60 | 8x | 257 | 4.28 | preset dt, 1116 hitsounds |
| 2026-12-07 | Rockefeller Street [Taeyang's Extra] DTHD | 1080p60 | 8x | 257 | 4.28 | preset dt, 957 hitsounds |
| 2026-12-07 | Override [Maruk's Expert] DTHD | 1080p60 | 8x | 262 | 4.36 | preset dt + background blur 15 + parallax 0.03: no cost |
