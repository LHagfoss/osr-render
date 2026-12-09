//! YouTube title, description and search tags for an upload, from the play's
//! `video.json` and `config.toml` › `[youtube]`. Every field is optional
//! there; a missing one keeps the built-in default.
//!
//! The caption's placeholders (see the parent module) work here too, plus
//! `emoji`, `skin`, `country`, `player_url`, `beatmap_url`, `score_url`,
//! `played_on`, `website`, `contact` and `hashtags`. A segment with a missing
//! value drops out, and a description line whose segments all drop goes with
//! them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Youtube, fill, result_word, tag, values};

const TITLE_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 5000;
/// YouTube's limit for all tags together: commas count, and a tag with a
/// space counts its quotes.
const TAGS_MAX: usize = 500;
/// YouTube ignores every hashtag in a description that has more than 15.
const HASHTAGS_MAX: usize = 15;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Template {
    /// Title segments, joined by spaces. Past 100 characters the segments
    /// with `{artist}`, then `{version}`, drop out before it is cut.
    pub title: Vec<String>,
    /// Lower-case the map's words in the title (`{mods}` stays as it is).
    pub lowercase_title: bool,
    /// `{emoji}`: the first entry whose word is in the song title or artist
    /// (any case), e.g. `santa = "🎅"`.
    pub title_emoji: BTreeMap<String, String>,
    /// Description lines, each a list of segments joined as they are; `[]`
    /// is a blank line.
    pub description: Vec<Vec<String>>,
    /// Your site, for `{website}`.
    pub website: Option<String>,
    /// How to reach you (an email or a handle), for `{contact}`.
    pub contact: Option<String>,
    /// `{hashtags}`, after `#Shorts` on a Short: always added, filled like
    /// the title.
    pub hashtags: Vec<String>,
    /// Hashtags added when the play has the mod, e.g. `DT = ["doubletime"]`.
    pub mod_hashtags: BTreeMap<String, Vec<String>>,
    /// Hashtags added when the word is in the song title or artist.
    pub song_hashtags: BTreeMap<String, Vec<String>>,
    /// Search tags (not shown on the page), filled like the title.
    pub tags: Vec<String>,
    /// Search tags added when the play has the mod.
    pub mod_tags: BTreeMap<String, Vec<String>>,
    /// Search tags and hashtags added when the play is a full combo.
    pub fc_tags: Vec<String>,
}

impl Default for Template {
    fn default() -> Self {
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let lines = |v: &[&[&str]]| v.iter().map(|l| strings(l)).collect::<Vec<_>>();
        let map = |v: &[(&str, &[&str])]| {
            v.iter()
                .map(|(k, tags)| (k.to_string(), strings(tags)))
                .collect::<BTreeMap<_, _>>()
        };
        Self {
            title: strings(&["{title}", "{emoji}", "+{mods}", "{pp}pp"]),
            lowercase_title: true,
            title_emoji: [("santa", "🎅"), ("padoru", "🎅"), ("christmas", "🎄")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            description: lines(&[
                &["player: {player_url}"],
                &["map: {beatmap_url}"],
                &["skin: {skin}"],
                &["website: {website}"],
                &["contact: {contact}"],
                &[],
                &["rendered with osr-render: https://github.com/LHagfoss/osr-render"],
                &[],
                &["{hashtags}"],
            ]),
            website: None,
            contact: None,
            hashtags: strings(&[
                "osu",
                "osugame",
                "osustandard",
                "osuplayer",
                "rhythmgame",
                "gaming",
                "{player}",
            ]),
            mod_hashtags: map(&[
                ("DT", &["doubletime"]),
                ("NC", &["nightcore"]),
                ("HD", &["hidden"]),
                ("HR", &["hardrock"]),
                ("FL", &["flashlight"]),
            ]),
            song_hashtags: map(&[
                ("santa", &["santa", "christmas"]),
                ("padoru", &["padoru", "christmas"]),
            ]),
            tags: strings(&[
                "osu",
                "osu!",
                "osugame",
                "osu game",
                "osu replay",
                "osu gameplay",
                "osu standard",
                "rhythm game",
                "{player}",
                "{player} osu",
                "{title}",
                "{artist}",
                "{artist} {title}",
                "{title} {version}",
                "{creator}",
                "{mods}",
                "{pp}pp",
                "osu top play",
                "{skin}",
                "osu {skin} skin",
                "osu skin",
            ]),
            mod_tags: map(&[
                ("DT", &["doubletime", "dt"]),
                ("NC", &["nightcore", "nc"]),
                ("HD", &["hidden", "hd"]),
                ("HR", &["hardrock", "hr"]),
                ("FL", &["flashlight", "fl"]),
                ("EZ", &["easy"]),
                ("HT", &["halftime"]),
            ]),
            fc_tags: strings(&["fc", "full combo"]),
        }
    }
}

/// YouTube rejects `<` and `>` in titles and descriptions.
fn sanitize(text: &str) -> String {
    text.replace(['<', '>'], "")
}

fn mod_list(mods: &str) -> impl Iterator<Item = &str> {
    (0..mods.len() / 2).filter_map(|i| mods.get(i * 2..i * 2 + 2))
}

/// Song title and artist in lower case, for the word lookups.
fn song(sidecar: &Value) -> String {
    format!(
        "{} {}",
        sidecar["map"]["title"].as_str().unwrap_or(""),
        sidecar["map"]["artist"].as_str().unwrap_or("")
    )
    .to_lowercase()
}

fn hashtags(
    t: &Template,
    sidecar: &Value,
    post: &Value,
    vals: &BTreeMap<&str, String>,
) -> Vec<String> {
    let song = song(sidecar);
    let mods = vals.get("mods").map(String::as_str).unwrap_or("");
    let mut all: Vec<String> = Vec::new();
    if post["format"] != "long" {
        all.push("Shorts".into());
    }
    all.extend(t.hashtags.iter().filter_map(|s| fill(s, vals)));
    for m in mod_list(mods) {
        all.extend(t.mod_hashtags.get(m).into_iter().flatten().cloned());
    }
    if result_word(&sidecar["play"]) == "FC" {
        all.push("fullcombo".into());
    }
    for (word, tags) in &t.song_hashtags {
        if song.contains(&word.to_lowercase()) {
            all.extend(tags.iter().cloned());
        }
    }
    let mut out: Vec<String> = Vec::new();
    for raw in all {
        // Keep "#Shorts" as YouTube writes it; the rest as TikTok links them.
        let h = if raw == "Shorts" { raw } else { tag(&raw) };
        if !h.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&h)) {
            out.push(h);
        }
    }
    out.truncate(HASHTAGS_MAX);
    out
}

/// The caption's values plus the ones only YouTube uses.
fn all_values(t: &Template, sidecar: &Value, post: &Value) -> BTreeMap<&'static str, String> {
    let mut vals = values(sidecar);
    let s = |v: &Value| v.as_str().map(str::to_string);
    let song = song(sidecar);
    let extra = [
        (
            "emoji",
            t.title_emoji
                .iter()
                .find(|(word, _)| song.contains(&word.to_lowercase()))
                .map(|(_, e)| e.clone()),
        ),
        (
            "skin",
            s(&sidecar["render"]["skin"]).filter(|s| s != "none"),
        ),
        ("country", s(&sidecar["player"]["country"])),
        (
            "player_url",
            sidecar["player"]["user_id"]
                .as_u64()
                .map(|id| format!("https://osu.ppy.sh/users/{id}")),
        ),
        (
            "beatmap_url",
            s(&sidecar["map"]["url"]).or_else(|| s(&post["beatmap_url"])),
        ),
        (
            "score_url",
            s(&sidecar["play"]["score_url"]).or_else(|| s(&post["score_url"])),
        ),
        (
            "played_on",
            s(&sidecar["play"]["played_at"]).and_then(|d| d.get(..10).map(str::to_string)),
        ),
        ("website", t.website.clone()),
        ("contact", t.contact.clone()),
    ];
    for (k, v) in extra {
        if let Some(v) = v.filter(|v| !v.trim().is_empty()) {
            vals.insert(k, v);
        }
    }
    let tags = hashtags(t, sidecar, post, &vals);
    if !tags.is_empty() {
        let line = tags.iter().map(|h| format!("#{h}")).collect::<Vec<_>>();
        vals.insert("hashtags", line.join(" "));
    }
    vals
}

fn title(t: &Template, vals: &BTreeMap<&str, String>) -> String {
    let vals: BTreeMap<&str, String> = vals
        .iter()
        .map(|(&k, v)| {
            let v = if t.lowercase_title && k != "mods" {
                v.to_lowercase()
            } else {
                v.clone()
            };
            (k, v)
        })
        .collect();
    let render = |segments: &[&String]| {
        sanitize(
            &segments
                .iter()
                .filter_map(|s| fill(s, &vals))
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    let mut segments: Vec<&String> = t.title.iter().collect();
    let mut out = render(&segments);
    for key in ["{artist}", "{version}"] {
        if out.chars().count() <= TITLE_MAX {
            break;
        }
        segments.retain(|s| !s.contains(key));
        out = render(&segments);
    }
    let out = out.chars().take(TITLE_MAX).collect::<String>();
    match out.trim() {
        "" => "osu! replay".to_string(),
        text => text.to_string(),
    }
}

fn description(t: &Template, vals: &BTreeMap<&str, String>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in &t.description {
        let text = line
            .iter()
            .filter_map(|s| fill(s, vals))
            .collect::<String>();
        let text = text.trim_end();
        if line.is_empty() {
            // One blank line between blocks, none at the start.
            if lines.last().is_some_and(|l| !l.is_empty()) {
                lines.push(String::new());
            }
        } else if !text.trim().is_empty() {
            lines.push(text.to_string());
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let text = sanitize(&lines.join("\n"));
    text[..text.floor_char_boundary(DESCRIPTION_MAX)].to_string()
}

fn tags(t: &Template, sidecar: &Value, vals: &BTreeMap<&str, String>) -> Vec<String> {
    let mods = vals.get("mods").map(String::as_str).unwrap_or("");
    let mut all: Vec<String> = t.tags.iter().filter_map(|s| fill(s, vals)).collect();
    if result_word(&sidecar["play"]) == "FC" {
        all.extend(t.fc_tags.iter().cloned());
    }
    for m in mod_list(mods) {
        all.extend(t.mod_tags.get(m).into_iter().flatten().cloned());
    }
    let mut out: Vec<String> = Vec::new();
    let mut used = 0;
    for raw in all {
        let tag = raw
            .replace(['<', '>', ',', '"'], "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if tag.is_empty() || tag.chars().count() > 100 || out.contains(&tag) {
            continue;
        }
        let cost = tag.chars().count()
            + if tag.contains(' ') { 2 } else { 0 }
            + usize::from(!out.is_empty());
        if used + cost <= TAGS_MAX {
            used += cost;
            out.push(tag);
        }
    }
    out
}

/// Title, description and tags for one upload. `post` is the folder's
/// `post.json` (format, and the links as a fallback).
pub fn metadata(t: &Template, sidecar: &Value, post: &Value) -> Youtube {
    let vals = all_values(t, sidecar, post);
    Youtube {
        title: title(t, &vals),
        description: description(t, &vals),
        tags: tags(t, sidecar, &vals),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sidecar(mods: &str, misses: u64) -> Value {
        json!({
            "map": { "artist": "MOMOIRO CLOVER Z", "title": "SANTA SAN (Cut Ver.)",
                     "version": "FukA's Extra", "creator": "KeyWee", "stars": 7.84,
                     "url": "https://osu.ppy.sh/beatmaps/4898204" },
            "player": { "name": "Lagos", "country": "NO", "user_id": 23059105 },
            "play": { "mods": mods, "accuracy": 96.2, "pp": 330.0, "pp_official": 325.0,
                      "max_combo": 465, "map_max_combo": 745, "map_rank": 3536, "rank": "A",
                      "counts": { "miss": misses },
                      "score_url": "https://osu.ppy.sh/scores/5066745381",
                      "played_at": "2025-06-27T16:11:58Z" },
            "render": { "skin": "dinglekito" },
        })
    }

    fn post(format: &str) -> Value {
        json!({ "format": format })
    }

    #[test]
    fn default_title_is_lower_case_with_mods_as_they_are() {
        let m = metadata(&Template::default(), &sidecar("DTHD", 11), &post("long"));
        assert_eq!(m.title, "santa san (cut ver.) 🎅 +DTHD 325pp");
        let mut s = sidecar("", 11);
        s["map"]["title"] = json!("Myths Orbis");
        s["map"]["artist"] = json!("Raimukun");
        let m = metadata(&Template::default(), &s, &post("long"));
        assert_eq!(m.title, "myths orbis 325pp");
    }

    #[test]
    fn long_title_drops_artist_then_version_before_cutting() {
        let t = Template {
            title: ["{artist} -", "{title}", "[{version}]", "{pp}pp"]
                .map(String::from)
                .to_vec(),
            ..Template::default()
        };
        let mut s = sidecar("", 0);
        s["map"]["artist"] = json!("A".repeat(40));
        s["map"]["version"] = json!("V".repeat(80));
        let m = metadata(&t, &s, &post("long"));
        assert_eq!(m.title, "santa san (cut ver.) 325pp");
        s["map"]["title"] = json!("T".repeat(200));
        let m = metadata(&t, &s, &post("long"));
        assert_eq!(m.title.chars().count(), TITLE_MAX);
    }

    #[test]
    fn description_is_links_skin_and_hashtags() {
        let m = metadata(&Template::default(), &sidecar("DTHD", 11), &post("long"));
        assert_eq!(
            m.description,
            "player: https://osu.ppy.sh/users/23059105\n\
             map: https://osu.ppy.sh/beatmaps/4898204\n\
             skin: dinglekito\n\n\
             rendered with osr-render: https://github.com/LHagfoss/osr-render\n\n\
             #osu #osugame #osustandard #osuplayer #rhythmgame #gaming #lagos \
             #doubletime #hidden #santa #christmas"
        );
    }

    #[test]
    fn shorts_lead_with_the_shorts_hashtag_and_website_shows_when_set() {
        let t = Template {
            website: Some("https://example.com".into()),
            contact: Some("me@example.com".into()),
            ..Template::default()
        };
        let mut s = sidecar("", 0);
        s["play"]["max_combo"] = json!(745);
        let m = metadata(&t, &s, &post("short"));
        assert!(m.description.contains(
            "skin: dinglekito\nwebsite: https://example.com\ncontact: me@example.com\n\n"
        ));
        assert!(m.description.ends_with(
            "#Shorts #osu #osugame #osustandard #osuplayer #rhythmgame #gaming #lagos \
             #fullcombo #santa #christmas"
        ));
    }

    #[test]
    fn tags_add_mods_and_fc_and_fit_the_budget() {
        let mut s = sidecar("DTHD", 0);
        s["play"]["max_combo"] = json!(745);
        let m = metadata(&Template::default(), &s, &post("long"));
        for want in [
            "osu",
            "lagos",
            "santa san (cut ver.)",
            "dthd",
            "doubletime",
            "hidden",
            "fc",
        ] {
            assert!(
                m.tags.iter().any(|t| t == want),
                "missing {want}: {:?}",
                m.tags
            );
        }
        let len: usize = m
            .tags
            .iter()
            .map(|t| t.chars().count() + if t.contains(' ') { 2 } else { 0 })
            .sum::<usize>()
            + m.tags.len()
            - 1;
        assert!(len <= TAGS_MAX);
    }

    #[test]
    fn partial_toml_keeps_defaults() {
        let t: Template = toml::from_str("website = \"https://example.com\"").unwrap();
        assert_eq!(t.website.as_deref(), Some("https://example.com"));
        assert_eq!(t.title, Template::default().title);
    }
}
