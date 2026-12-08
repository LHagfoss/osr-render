//! Bakes the git commit into the binary (`OSR_GIT_COMMIT`, "unknown" outside a
//! checkout) so every render can say which code made it.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn main() {
    // Rerun when the checked-out commit moves or the sources change (dirty flag).
    for p in ["src", "build.rs", "Cargo.toml"] {
        println!("cargo:rerun-if-changed={p}");
    }
    if let Some(head) = git(&["rev-parse", "--git-path", "HEAD"]) {
        println!("cargo:rerun-if-changed={head}");
    }
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--git-path", &r])
    {
        println!("cargo:rerun-if-changed={path}");
    }
    let commit = match git(&["rev-parse", "--short=9", "HEAD"]) {
        Some(sha) => {
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some();
            if dirty { format!("{sha}-dirty") } else { sha }
        }
        None => "unknown".into(),
    };
    println!("cargo:rustc-env=OSR_GIT_COMMIT={commit}");
}
