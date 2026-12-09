//! YouTube title, description and search tags for an upload, from the play's
//! `video.json` and `config.toml` › `[youtube]`. Every field is optional
//! there; a missing one keeps the built-in default.
//!
//! The caption's placeholders (see the parent module) work here too, plus
//! `skin`, `country`, `player_url`, `beatmap_url`, `score_url`, `played_on`,
//! `website`, `contact` and `hashtags`. A segment with a missing value drops
//! out, and a description line whose segments all drop goes with them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Youtube, fill, result_word, values};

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
    /// Write the title in lower case.
    pub lowercase_title: bool,
    /// Description lines, each a list of segments joined as they are; `[]`
    /// is a blank line.
    pub description: Vec<Vec<String>>,
    /// Your site, for `{website}`.
    pub website: Option<String>,
    /// How to reach you (an email or a handle), for `{contact}`.
    pub contact: Option<String>,
    /// Search tags (not shown on the page), filled like the title.
    pub tags: Vec<String>,
    /// Added when the play has the mod, e.g. `DT = ["doubletime", "dt"]`.
    pub mod_tags: BTreeMap<String, Vec<String>>,
    /// Added when the play is a full combo.
    pub fc_tags: Vec<String>,
}

impl Default for Template {
    fn default() -> Self {
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let lines = |v: &[&[&str]]| v.iter().map(|l| strings(l)).collect::<Vec<_>>();
        Self {
            title: strings(&[
                "{player} |",
                "{artist} -",
                "{title}",
                "[{version}]",
                "+{mods}",
                "{acc}%",
                "{result}",
                "{pp}pp",
            ]),
            lowercase_title: true,
            description: lines(&[
                &[
                    "{player} | ",
                    "{artist} - ",
                    "{title}",
                    " [{version}]",
                    " +{mods}",
                ],
                &[
                    "{acc}%",
                    " · {result}",
                    " · {combo}/{max_combo}x",
                    " · {pp}pp",
                    " · {stars}★",
                    " · #{map_rank} on the map",
                ],
                &[],
                &["▶ player: {player}", " ({country})", " {player_url}"],
                &[
                    "▶ map: {artist} - {title} [{version}]",
                    " mapped by {creator}",
                ],
                &["▶ beatmap: {beatmap_url}"],
                &["▶ score: {score_url}"],
                &["▶ played on {played_on}"],
                &["▶ skin: {skin}"],
                &[],
                &["website: {website}"],
                &["contact: {contact}"],
                &["rendered with osr-render: https://github.com/LHagfoss/osr-render"],
                &[],
                &["{hashtags}"],
            ]),
            website: None,
            contact: None,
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
            mod_tags: [
                ("DT", &["doubletime", "dt"][..]),
                ("NC", &["nightcore", "nc"]),
                ("HD", &["hidden", "hd"]),
                ("HR", &["hardrock", "hr"]),
                ("FL", &["flashlight", "fl"]),
                ("EZ", &["easy"]),
                ("HT", &["halftime"]),
            ]
            .into_iter()
            .map(|(m, tags)| (m.to_string(), strings(tags)))
            .collect(),
            fc_tags: strings(&["fc", "full combo"]),
        }
    }
}

/// YouTube rejects `<` and `>` in titles and descriptions.
fn sanitize(text: &str) -> String {
    text.replace(['<', '>'], "")
}

/// The caption's values plus the ones only YouTube uses.
fn all_values(t: &Template, sidecar: &Value, post: &Value) -> BTreeMap<&'static str, String> {
    let mut vals = values(sidecar);
    let s = |v: &Value| v.as_str().map(str::to_string);
    let shorts = post["format"] != "long";
    let hashtags: Vec<String> = shorts
        .then(|| "Shorts".to_string())
        .into_iter()
        .chain(
            post["hashtags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(&s),
        )
        .take(HASHTAGS_MAX)
        .map(|h| format!("#{}", h.trim_start_matches('#')))
        .collect();
    let extra = [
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
        ("hashtags", Some(hashtags.join(" "))),
    ];
    for (k, v) in extra {
        if let Some(v) = v.filter(|v| !v.trim().is_empty()) {
            vals.insert(k, v);
        }
    }
    vals
}

fn title(t: &Template, vals: &BTreeMap<&str, String>) -> String {
    let render = |segments: &[&String]| {
        let text = sanitize(
            &segments
                .iter()
                .filter_map(|s| fill(s, vals))
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        );
        if t.lowercase_title {
            text.to_lowercase()
        } else {
            text
        }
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
    for m in (0..mods.len() / 2).filter_map(|i| mods.get(i * 2..i * 2 + 2)) {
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
/// `post.json` (format, hashtags and the links as a fallback).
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
            "map": { "artist": "Turbo", "title": "PADORU / PADORU", "version": "Reform's Expert",
                     "creator": "KeyWee", "stars": 8.06,
                     "url": "https://osu.ppy.sh/beatmaps/4869656" },
            "player": { "name": "Lagos", "country": "NO", "user_id": 23059105 },
            "play": { "mods": mods, "accuracy": 94.48, "pp": 459.6, "pp_official": 421.0,
                      "max_combo": 76, "map_max_combo": 186, "map_rank": 5342, "rank": "A",
                      "counts": { "miss": misses },
                      "score_url": "https://osu.ppy.sh/scores/4355174967",
                      "played_at": "2025-02-14T19:55:37Z" },
            "render": { "skin": "dinglekito" },
        })
    }

    fn post(format: &str) -> Value {
        json!({ "format": format, "hashtags": ["osu", "osugame", "doubletime"] })
    }

    #[test]
    fn default_title_is_lower_case() {
        let m = metadata(&Template::default(), &sidecar("DTHD", 2), &post("long"));
        assert_eq!(
            m.title,
            "lagos | turbo - padoru / padoru [reform's expert] +dthd 94.48% 2 misses 421pp"
        );
    }

    #[test]
    fn long_title_drops_artist_then_version_before_cutting() {
        let mut s = sidecar("", 0);
        s["map"]["artist"] = json!("A".repeat(40));
        s["map"]["version"] = json!("V".repeat(70));
        let m = metadata(&Template::default(), &s, &post("long"));
        assert!(!m.title.contains("aaaa"));
        assert!(!m.title.contains("vvvv"));
        assert!(m.title.starts_with("lagos | padoru / padoru 94.48%"));
        s["map"]["title"] = json!("T".repeat(200));
        let m = metadata(&Template::default(), &s, &post("long"));
        assert_eq!(m.title.chars().count(), TITLE_MAX);
    }

    #[test]
    fn description_has_the_play_links_and_hashtags() {
        let m = metadata(&Template::default(), &sidecar("DTHD", 2), &post("long"));
        let d = &m.description;
        assert!(d.starts_with(
            "Lagos | Turbo - PADORU / PADORU [Reform's Expert] +DTHD\n\
             94.48% · 2 misses · 76/186x · 421pp · 8.06★ · #5342 on the map\n\n"
        ));
        assert!(d.contains("▶ player: Lagos (NO) https://osu.ppy.sh/users/23059105\n"));
        assert!(d.contains("▶ beatmap: https://osu.ppy.sh/beatmaps/4869656\n"));
        assert!(d.contains("▶ score: https://osu.ppy.sh/scores/4355174967\n"));
        assert!(d.contains("▶ played on 2025-02-14\n▶ skin: dinglekito\n\n"));
        // No website or contact set: those lines drop, no double blank line.
        assert!(!d.contains("website") && !d.contains("contact") && !d.contains("\n\n\n"));
        assert!(d.ends_with("\n\n#osu #osugame #doubletime"));
    }

    #[test]
    fn shorts_get_the_shorts_hashtag_and_website_shows_when_set() {
        let t = Template {
            website: Some("https://example.com".into()),
            contact: Some("me@example.com".into()),
            ..Template::default()
        };
        let m = metadata(&t, &sidecar("", 0), &post("short"));
        assert!(
            m.description
                .contains("website: https://example.com\ncontact: me@example.com\n")
        );
        assert!(m.description.ends_with("#Shorts #osu #osugame #doubletime"));
        // Nomod: the "+{mods}" segment drops.
        assert!(m.title.contains("[reform's expert] 94.48% 76/186x 421pp"));
    }

    #[test]
    fn tags_add_mods_and_fc_and_fit_the_budget() {
        let mut s = sidecar("DTHD", 0);
        s["play"]["max_combo"] = json!(186);
        let m = metadata(&Template::default(), &s, &post("long"));
        for want in [
            "osu",
            "lagos",
            "padoru / padoru",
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
        let mut seen = m.tags.clone();
        seen.dedup();
        assert_eq!(seen.len(), m.tags.len());
    }

    #[test]
    fn partial_toml_keeps_defaults() {
        let t: Template = toml::from_str("website = \"https://example.com\"").unwrap();
        assert_eq!(t.website.as_deref(), Some("https://example.com"));
        assert_eq!(t.title, Template::default().title);
    }
}
