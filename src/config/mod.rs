//! Paths, presets and credentials. The only code that touches
//! `~/.config/osr-render/`.

pub mod preset;

use std::path::PathBuf;

/// Runtime files live in the repo for source builds and in user data for packaged builds.
pub fn home() -> PathBuf {
    std::env::var_os("OSR_RENDER_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if option_env!("OSR_RENDER_PACKAGED") == Some("1") {
                return dirs::data_local_dir()
                    .map(|path| path.join("osr-render"))
                    .unwrap_or_else(|| PathBuf::from(".osr-render"));
            }
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        })
}

/// Finished videos only (and later their thumbnails and sidecar JSON).
pub fn out_dir() -> PathBuf {
    home().join("out")
}

/// Debug frames, test renders and logs: anything that is not a final video.
pub fn debug_dir() -> PathBuf {
    home().join("debug")
}

pub fn cache_dir() -> PathBuf {
    home().join("cache")
}

/// Installed skins (`skins/<name>/`).
pub fn skins_dir() -> PathBuf {
    home().join("skins")
}

/// `OSR_RENDER_CONFIG`, else `~/.config/osr-render`.
pub fn config_dir() -> PathBuf {
    std::env::var_os("OSR_RENDER_CONFIG")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config").join("osr-render")))
        .unwrap_or_else(|| PathBuf::from(".osr-render"))
}

/// osu! OAuth app (client credentials grant).
#[derive(Clone)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
}

/// Where credentials are read from, in order: `credentials.env` in the config
/// dir, then in the repo root (both `KEY=VALUE` lines).
pub fn credential_files() -> [PathBuf; 2] {
    [
        config_dir().join("credentials.env"),
        home().join("credentials.env"),
    ]
}

/// `OSU_CLIENT_ID` / `OSU_CLIENT_SECRET` from the environment, else the first
/// credentials file that has both. Never log the result.
pub fn credentials() -> Option<Credentials> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    if let (Some(client_id), Some(client_secret)) = (env("OSU_CLIENT_ID"), env("OSU_CLIENT_SECRET"))
    {
        return Some(Credentials {
            client_id,
            client_secret,
        });
    }
    credential_files().iter().find_map(|p| {
        let text = std::fs::read_to_string(p).ok()?;
        parse_env(&text)
    })
}

/// One `KEY=VALUE` line's value (quotes and `export ` stripped).
fn env_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let l = l.trim().trim_start_matches("export ");
        let (k, v) = l.split_once('=')?;
        (k.trim() == key)
            .then(|| v.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
            .filter(|v| !v.is_empty())
    })
}

fn parse_env(text: &str) -> Option<Credentials> {
    Some(Credentials {
        client_id: env_value(text, "OSU_CLIENT_ID")?,
        client_secret: env_value(text, "OSU_CLIENT_SECRET")?,
    })
}

/// TikTok developer app (Login Kit + Content Posting API).
#[derive(Clone)]
pub struct TiktokApp {
    pub client_key: String,
    pub client_secret: String,
}

/// `TIKTOK_CLIENT_KEY` / `TIKTOK_CLIENT_SECRET` from the environment, else the
/// first of the credentials files or the repo's `.env` that has both. Never log
/// the result.
pub fn tiktok_app() -> Option<TiktokApp> {
    let parse = |text: &str| {
        Some(TiktokApp {
            client_key: env_value(text, "TIKTOK_CLIENT_KEY")?,
            client_secret: env_value(text, "TIKTOK_CLIENT_SECRET")?,
        })
    };
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    if let (Some(client_key), Some(client_secret)) =
        (env("TIKTOK_CLIENT_KEY"), env("TIKTOK_CLIENT_SECRET"))
    {
        return Some(TiktokApp {
            client_key,
            client_secret,
        });
    }
    credential_files()
        .into_iter()
        .chain([home().join(".env")])
        .find_map(|p| parse(&std::fs::read_to_string(p).ok()?))
}

/// Desktop OAuth credentials for the YouTube Data API.
pub fn youtube_app() -> Option<Credentials> {
    let env = |key| std::env::var(key).ok().filter(|v| !v.trim().is_empty());
    if let (Some(client_id), Some(client_secret)) =
        (env("YOUTUBE_CLIENT_ID"), env("YOUTUBE_CLIENT_SECRET"))
    {
        return Some(Credentials {
            client_id,
            client_secret,
        });
    }
    credential_files()
        .into_iter()
        .chain([home().join(".env")])
        .find_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            Some(Credentials {
                client_id: env_value(&text, "YOUTUBE_CLIENT_ID")?,
                client_secret: env_value(&text, "YOUTUBE_CLIENT_SECRET")?,
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dotenv_credentials() {
        let c = parse_env("# osu\nOSU_CLIENT_ID=123\nexport OSU_CLIENT_SECRET=\"abc\"\n").unwrap();
        assert_eq!(c.client_id, "123");
        assert_eq!(c.client_secret, "abc");
        assert!(parse_env("OSU_CLIENT_ID=1\n").is_none());
    }
}
