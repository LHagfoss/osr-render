Drop local test files here (git-ignored):

- `map.osu`    beatmap difficulty file
- `replay.osr` replay played on that difficulty
- `audio.mp3`  the beatmap's audio (the `AudioFilename` from the .osu)

Any names work; the CLI takes explicit paths. With exactly one file of each
kind here, `cargo run -- --test-assets` picks them up automatically (M1).
