//! The post caption for a short, from a template in `config.toml` › `[caption]`.
//! Every field is optional there; a missing one keeps the built-in default.
//!
//! A template line is a list of segments. A segment is dropped when any
//! `{placeholder}` in it has no value (no pp for an unranked map, no mods for
//! nomod), so one template fits every play. Placeholders: `title`, `version`,
//! `artist`, `creator`, `mods`, `acc`, `result`, `pp`, `stars`, `map_rank`,
//! `player`, `combo`, `max_combo`, `misses`, `grade`.

pub mod youtube;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Template {
    /// Line 1, joined by spaces: what the viewer reads first.
    pub hook: Vec<String>,
    /// Line 2, joined by " · ".
    pub details: Vec<String>,
    /// Always added, in this order.
    pub hashtags: Vec<String>,
    /// Added when the play has the mod, e.g. `DT = ["doubletime"]`.
    pub mod_hashtags: BTreeMap<String, Vec<String>>,
    /// Added when the play is a full combo.
    pub fc_hashtags: Vec<String>,
    /// Added when the word appears in the song title or artist (any case),
    /// e.g. `padoru = ["padoru"]`.
    pub song_hashtags: BTreeMap<String, Vec<String>>,
    /// Hashtags past this many are left out.
    pub max_hashtags: usize,
}

impl Default for Template {
    fn default() -> Self {
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let map = |v: &[(&str, &[&str])]| {
            v.iter()
                .map(|(k, tags)| (k.to_string(), strings(tags)))
                .collect::<BTreeMap<_, _>>()
        };
        Self {
            hook: strings(&["{pp}pp", "{result}", "on {title}", "[{version}]", "+{mods}"]),
            details: strings(&[
                "{acc}%",
                "{stars}★",
                "#{map_rank} on the map",
                "played by {player}",
                "{artist} - {title}, mapped by {creator}",
            ]),
            hashtags: strings(&["osu", "osugame", "rhythmgame", "fyp"]),
            mod_hashtags: map(&[
                ("DT", &["doubletime"]),
                ("NC", &["nightcore"]),
                ("HR", &["hardrock"]),
                ("FL", &["flashlight"]),
            ]),
            fc_hashtags: strings(&["fullcombo"]),
            song_hashtags: map(&[("padoru", &["padoru"])]),
            max_hashtags: 6,
        }
    }
}

/// Caption text and the hashtags it ends with (without `#`).
pub struct Caption {
    pub text: String,
    pub hashtags: Vec<String>,
}

/// "FC", "1 miss", "3 misses", or "212/224x" for a miss-free sliderbreak.
pub fn result_word(play: &Value) -> String {
    let misses = play["counts"]["miss"].as_u64().unwrap_or(0);
    let combo = play["max_combo"].as_u64().unwrap_or(0);
    let max = play["map_max_combo"].as_u64().unwrap_or(0);
    match misses {
        0 if max == 0 || combo >= max => "FC".into(),
        0 => format!("{combo}/{max}x"),
        1 => "1 miss".into(),
        n => format!("{n} misses"),
    }
}

/// Placeholder values from the sidecar JSON; an absent or empty value is left out.
pub(crate) fn values(sidecar: &Value) -> BTreeMap<&'static str, String> {
    let (map, play) = (&sidecar["map"], &sidecar["play"]);
    let s = |v: &Value| v.as_str().map(str::to_string);
    let n = |v: &Value| v.as_u64().map(|x| x.to_string());
    let pairs = [
        ("title", s(&map["title"])),
        ("version", s(&map["version"])),
        ("artist", s(&map["artist"])),
        ("creator", s(&map["creator"])),
        ("mods", s(&play["mods"])),
        ("acc", play["accuracy"].as_f64().map(|a| format!("{a:.2}"))),
        ("result", Some(result_word(play))),
        (
            "pp",
            play["pp_official"]
                .as_f64()
                .or(play["pp"].as_f64())
                .map(|p| format!("{p:.0}")),
        ),
        ("stars", map["stars"].as_f64().map(|x| format!("{x:.2}"))),
        ("map_rank", n(&play["map_rank"])),
        ("player", s(&sidecar["player"]["name"])),
        ("combo", n(&play["max_combo"])),
        ("max_combo", n(&play["map_max_combo"])),
        ("misses", n(&play["counts"]["miss"])),
        ("grade", s(&play["rank"])),
    ];
    pairs
        .into_iter()
        .filter_map(|(k, v)| Some((k, v.filter(|v| !v.trim().is_empty())?)))
        .collect()
}

/// Fill one segment, or `None` if a placeholder has no value. An unknown
/// placeholder also drops the segment, so a typo shows as a missing part.
pub(crate) fn fill(segment: &str, vals: &BTreeMap<&str, String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = segment;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let close = rest[open..].find('}')? + open;
        out.push_str(vals.get(&rest[open + 1..close])?);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn line(segments: &[String], sep: &str, vals: &BTreeMap<&str, String>) -> String {
    segments
        .iter()
        .filter_map(|s| fill(s, vals))
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(sep)
}

/// A hashtag as TikTok links it: lower case letters and digits only.
pub(crate) fn tag(raw: &str) -> String {
    raw.trim_start_matches('#')
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .flat_map(char::to_lowercase)
        .collect()
}

fn hashtags(t: &Template, sidecar: &Value) -> Vec<String> {
    let mods = sidecar["play"]["mods"].as_str().unwrap_or("");
    let mod_list: Vec<&str> = (0..mods.len() / 2)
        .filter_map(|i| mods.get(i * 2..i * 2 + 2))
        .collect();
    let song = format!(
        "{} {}",
        sidecar["map"]["title"].as_str().unwrap_or(""),
        sidecar["map"]["artist"].as_str().unwrap_or("")
    )
    .to_lowercase();
    let mut all: Vec<&String> = t.hashtags.iter().collect();
    if result_word(&sidecar["play"]) == "FC" {
        all.extend(&t.fc_hashtags);
    }
    for m in mod_list {
        all.extend(t.mod_hashtags.get(m).into_iter().flatten());
    }
    for (word, tags) in &t.song_hashtags {
        if song.contains(&word.to_lowercase()) {
            all.extend(tags);
        }
    }
    let mut out: Vec<String> = Vec::new();
    for raw in all {
        let t = tag(raw);
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out.truncate(t.max_hashtags);
    out
}

/// The post text: hook line, details line, hashtags line.
pub fn caption(t: &Template, sidecar: &Value) -> Caption {
    let vals = values(sidecar);
    let tags = hashtags(t, sidecar);
    let lines = [
        line(&t.hook, " ", &vals),
        line(&t.details, " · ", &vals),
        tags.iter()
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>()
            .join(" "),
    ];
    Caption {
        text: lines
            .into_iter()
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        hashtags: tags,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Youtube {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
}

/// Metadata from the short's caption text, for folders without a `video.json`.
pub fn youtube_from_caption(caption: &str, post: &Value) -> Youtube {
    let sanitize = |text: &str| text.replace(['<', '>'], "");
    let mut lines: Vec<_> = caption.trim().lines().collect();
    let mut hashtags = if post["format"] == "long" {
        vec![]
    } else {
        vec!["#Shorts".to_owned()]
    };
    if let Some(last) = lines.last()
        && !last.is_empty()
        && last
            .split_whitespace()
            .all(|word| word.starts_with('#') && word.len() > 1)
    {
        let last = lines.pop().expect("last line exists");
        for word in last.split_whitespace() {
            let word = sanitize(word);
            if word.len() > 1 && !hashtags.iter().any(|tag| tag.eq_ignore_ascii_case(&word)) {
                hashtags.push(word);
            }
        }
    }
    let title: String = sanitize(lines.first().copied().unwrap_or_default())
        .chars()
        .take(100)
        .collect();
    let title = if title.trim().is_empty() {
        "osu! replay".to_owned()
    } else {
        title
    };
    let mut footer = String::new();
    for (key, label) in [("beatmap_url", "Beatmap"), ("score_url", "Score")] {
        if let Some(url) = post[key]
            .as_str()
            .filter(|url| url.starts_with("https://") && url.len() <= 2048)
        {
            footer.push_str(&format!("{label}: {}\n", sanitize(url)));
        }
    }
    let mut budget = 500;
    let mut tags = Vec::new();
    let mut description_tags = Vec::new();
    for hashtag in hashtags {
        let cost = hashtag.chars().count() - 1 + usize::from(!tags.is_empty());
        let description_bytes =
            description_tags.iter().map(String::len).sum::<usize>() + description_tags.len();
        if cost <= budget && footer.len() + description_bytes + hashtag.len() <= 5000 {
            budget -= cost;
            tags.push(hashtag[1..].to_owned());
            description_tags.push(hashtag);
        }
    }
    // Keep URLs and hashtags intact when trimming the caption to YouTube's byte limit.
    footer.push_str(&description_tags.join(" "));
    let body = sanitize(&lines.join("\n"));
    let body =
        body[..body.floor_char_boundary(5000_usize.saturating_sub(footer.len() + 2))].trim_end();
    let description = if body.is_empty() {
        footer
    } else {
        format!("{body}\n\n{footer}")
    };
    Youtube {
        title,
        description,
        tags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn youtube_metadata_keeps_links_and_shorts_tag_when_trimming_unicode() {
        let caption = format!("<{}>\n#osu #shorts", "音".repeat(2000));
        let meta = youtube_from_caption(
            &caption,
            &json!({"beatmap_url": "https://osu.ppy.sh/beatmaps/1"}),
        );
        assert_eq!(meta.title, "音".repeat(100));
        assert!(meta.description.len() <= 5000);
        assert!(
            meta.description
                .ends_with("Beatmap: https://osu.ppy.sh/beatmaps/1\n#Shorts #osu")
        );
        assert_eq!(meta.tags, ["Shorts", "osu"]);
    }

    #[test]
    fn youtube_long_video_has_no_shorts_tag() {
        let meta = youtube_from_caption("hook\n#osu #fyp", &json!({"format": "long"}));
        assert_eq!(meta.tags, ["osu", "fyp"]);
        assert!(!meta.description.contains("#Shorts"));
    }

    fn sidecar(misses: u64, combo: u64, rank: Option<u64>, mods: &str, pp: Option<f64>) -> Value {
        json!({
            "map": { "artist": "Krewella", "title": "Say Goodbye", "version": "Extra",
                     "creator": "ArMiN", "stars": 7.912 },
            "player": { "name": "Lagos" },
            "play": { "mods": mods, "accuracy": 95.87, "pp": pp, "pp_official": null,
                      "max_combo": combo, "map_max_combo": 368, "map_rank": rank,
                      "rank": "S", "counts": { "miss": misses } },
        })
    }

    #[test]
    fn default_template() {
        let c = caption(
            &Template::default(),
            &sidecar(0, 368, Some(385), "DTHD", Some(318.4)),
        );
        let lines: Vec<&str> = c.text.lines().collect();
        assert_eq!(lines[0], "318pp FC on Say Goodbye [Extra] +DTHD");
        assert_eq!(
            lines[1],
            "95.87% · 7.91★ · #385 on the map · played by Lagos · Krewella - Say Goodbye, mapped by ArMiN"
        );
        assert_eq!(
            lines[2],
            "#osu #osugame #rhythmgame #fyp #fullcombo #doubletime"
        );
    }

    #[test]
    fn segments_without_a_value_drop_out() {
        let c = caption(&Template::default(), &sidecar(3, 100, None, "", None));
        let lines: Vec<&str> = c.text.lines().collect();
        assert_eq!(lines[0], "3 misses on Say Goodbye [Extra]");
        assert!(!lines[1].contains("on the map"));
        assert_eq!(c.hashtags, ["osu", "osugame", "rhythmgame", "fyp"]);
    }

    #[test]
    fn song_and_mod_tags_dedupe_and_cap() {
        let t = Template {
            hashtags: vec!["#OSU".into(), "osu!".into()],
            song_hashtags: [("krewella".into(), vec!["Krewella".into()])].into(),
            max_hashtags: 3,
            ..Template::default()
        };
        let c = caption(&t, &sidecar(0, 368, None, "HDHR", None));
        assert_eq!(c.hashtags, ["osu", "fullcombo", "hardrock"]);
    }

    #[test]
    fn fill_rules() {
        let vals: BTreeMap<&str, String> = [("a", "1".to_string())].into();
        assert_eq!(fill("x{a}y", &vals).as_deref(), Some("x1y"));
        assert_eq!(fill("{b}", &vals), None);
        assert_eq!(fill("{a", &vals), None);
        assert_eq!(fill("plain", &vals).as_deref(), Some("plain"));
    }

    #[test]
    fn result_words() {
        for (misses, combo, want) in [
            (0, 368, "FC"),
            (0, 212, "212/368x"),
            (1, 100, "1 miss"),
            (5, 171, "5 misses"),
        ] {
            assert_eq!(
                result_word(&sidecar(misses, combo, None, "", None)["play"]),
                want
            );
        }
    }

    #[test]
    fn partial_toml_keeps_defaults() {
        let t: Template = toml::from_str("hashtags = [\"osu\"]").unwrap();
        assert_eq!(t.hashtags, ["osu"]);
        assert_eq!(t.hook, Template::default().hook);
    }
}
