# Contributing

Open a pull request for a small fix or documentation update. For a larger
feature or a new dependency, open an issue first to discuss the approach.

## Local checks

Use Rust 1.100.1 to match CI. Full render verification requires Apple Silicon
with Metal and FFmpeg with `h264_videotoolbox`. Run these checks from the repo
root.

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

GitHub Actions runs formatting, type checking, and Clippy. For renderer
changes, verify with a release render. For visual changes, inspect a debug
frame and describe what you verified in the PR.

## Pull requests

Branch from `main` and keep the PR focused. Use Conventional Commits for
commit messages and PR titles, for example
`fix(sim): count a forced miss before the next hit`. Use your own authorship
in commits and PRs and omit AI attribution. See [AGENTS.md](AGENTS.md) for
project conventions and fixture handling.
