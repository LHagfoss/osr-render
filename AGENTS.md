# AGENTS.md

## What this is

`osr-render`: a headless osu! (standard mode) replay renderer in Rust. It
parses a `.osu` beatmap and an `.osr` replay, renders each frame offscreen
with `wgpu` on Metal (Apple Silicon), and pipes raw RGBA frames into `ffmpeg`
(`h264_videotoolbox`), muxing the beatmap audio.

The architecture and milestones are in `PROJECT_PLAN.md`. Where the project
stands is in `PROGRESS.md`.

## Session start and end (state persistence)

Context does not survive between sessions; these files do.

1. **Start:** read `PROGRESS.md` first, then the milestone you are on in
   `PROJECT_PLAN.md`, then `LOG.md` in the main checkout (local,
   gitignored: uploads, accounts, open questions for the user; add a dated
   line when you do something there, never secrets). Do not re-derive decisions already recorded in the
   Decisions log.
2. **During:** when you make a non-obvious choice (a formula, an offset, a
   crate API quirk, a ffmpeg flag), add one line to `PROGRESS.md` ›
   Decisions log with the reason.
3. **End of every milestone or session:** update `PROGRESS.md`: what works
   (with the command that proves it), what is broken, and the **exact next
   step** (a file and a function, not "continue M2"). Tick the checkbox in
   `PROJECT_PLAN.md`.

## Ways to hurt the user

1. **Losing their files.** `assets/test/`, `~/Downloads` and
   `~/.config/osr-render/` (presets, credentials) are the user's. Never
   delete, move or overwrite them; tests use temp dirs, not the real config.
   Write final videos to `out/`, downloads to `cache/`, and everything
   else (debug PNGs, test renders, logs) to `debug/`. `out/` holds only
   videos the user asked for, so they can find them. Never print or log
   `credentials.toml` or the API token.
2. **Losing their work.** No `git reset --hard`, `git rebase`, force-push,
   `git stash` or `git checkout -- .` on a dirty tree.
3. **Killing by pattern.** No `pkill`/`killall ffmpeg`: the user may be
   running their own ffmpeg. Stop only the child you spawned, by its handle.
4. **Hammering osu! servers.** Cache every download by ID/hash and reuse
   it; no fetch loops in tests (use fixtures in `assets/test/`).
5. **Filling the disk.** Raw 1080p RGBA is ~500 MB/s at 60 fps. Never dump
   raw frames to disk; always pipe. Keep debug PNG dumps to a handful of
   frames. Clean `target/` if it passes 20 GB.
6. **Wasting the machine.** Long renders run in the background with a log
   file; don't sleep-poll them.

## Workflow

- Work milestone by milestone (M1 → M5). A milestone is done only when
  its verification checks in `PROJECT_PLAN.md` pass.
- Inspect before changing; smallest scoped change.
- Before writing code against `rosu-map`, `rosu-replay` or `wgpu`, check the
  current API (Context7 or `cargo doc --open -p <crate>`); `wgpu` breaks its
  API every major version. Record surprises in the Decisions log.
- Prefer crate functionality over hand-rolled code (e.g. `rosu-map` slider
  curve evaluation) unless it is too slow per frame; then cache per object.

## Versions

- `src/version.rs` › `LOOK`: raise it by one in any change that makes the
  same replay and preset render differently (HUD, gameplay drawing, audio
  mix, cuts). `osr-render library` then lists every older video as stale.
  Do not raise it for refactors, CLI or docs changes.
- Releases: bump `version` in `Cargo.toml` (semver, `0.x` while the CLI is
  young), merge, then the user tags `vX.Y.Z` on main; CI builds the binaries.

## Checks

Run before calling anything done:

- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test` (unit tests for the math in `src/sim/` are cheap and required)
- Renders: `cargo run --release -- ...`. Debug builds are fine for parsing,
  never for timing numbers.

### Tests

- Every formula in `src/sim/` (preempt, fade-in, radius, playfield transform,
  HR flip, DT/HT rate, slider ball position) gets a table test with values
  from the osu! wiki or a known map.
- A visual change gets a debug PNG in `debug/` that you actually look at
  (Read the image), not just "it ran".
- No sleeps in tests.

## Code layout rules

- `parser/` knows file formats; nothing else touches `rosu-map`/`rosu-replay`
  types. It outputs plain structs in map time (ms, `f64`) and osu! pixels.
- `sim/` is pure CPU, no GPU types: given a time `t`, produce a draw list.
  That keeps it unit-testable.
- `render/` turns a draw list into pixels; it knows nothing about osu! rules.
- `encode/` owns the ffmpeg child; `audio/` owns music offsets and hit sounds.
- `skin/` reads skin folders (`skin.ini`, textures into one atlas, sample
  files); `job.rs` wires one render together (preset → skin → sim → audio →
  render → encode).
- `thumbnail/` draws the play card on the CPU (thumbnail JPG, the result
  screen's layers and the HUD's player badge, packed into one overlay
  texture); `outputs.rs` writes the sidecar JSON, thumbnail and miss clips.
- `fetch/` is the only code that touches the network; `config/` the only
  code that touches `~/.config/osr-render/`.
- The CLI is for agents: never prompt, keep `--json` output stable, and
  update `skill/SKILL.md` in the same change as any CLI flag change.
- Files stay under ~800 lines; split by concern before that.

## Naming

Conventional Commits: `<type>(<scope>): <imperative summary>`; scopes are
`parser`, `sim`, `render`, `encode`, `audio`, `fetch`, `config`, `cli`,
`skill`, `docs`. Commit only when the
user asks.

## Commits and pull requests

- The user is the only author. No `Co-Authored-By` trailers, "Generated
  with" lines or any other AI attribution in commit messages or PR bodies:
  GitHub lists the trailer's account as a contributor.
- Work on a branch and open a PR; commit or push only when the user asks.
