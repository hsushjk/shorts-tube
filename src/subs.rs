//! Subtitle and danmaku sidecar files: .ass / .srt / .vtt with the same base name as the video,
//! plus language-tagged variants such as video.zh.ass and video.en.srt.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubTrack {
    /// `ass` | `srt` | `vtt`
    pub kind: String,
    /// Language or description label (may be empty; e.g. video.zh.ass -> "zh").
    pub label: String,
    /// File name relative to the video's directory.
    pub file: String,
    /// Sidecar file size in bytes. Used to pick the richest track when several exist
    /// (and so the default subtitle); 0 for rows written before this field existed.
    #[serde(default)]
    pub size: u64,
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "srt" => 0,
        "vtt" => 1,
        "ass" => 2,
        _ => 9,
    }
}

/// Returns whether a file name is a candidate subtitle sidecar (by extension).
pub fn is_sidecar_file_name(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((_, ext)) => matches!(ext.to_ascii_lowercase().as_str(), "ass" | "srt" | "vtt"),
        None => false,
    }
}

/// Pre-lowered sidecar index for one directory: built in a single pass over the sidecar names,
/// so matching each video is a couple of O(1) hash lookups instead of scanning every sidecar
/// (a directory can hold tens of thousands of .ass danmaku files).
#[derive(Default)]
pub struct SidecarIndex {
    /// Lowercased video stem -> candidate tracks (label "" = exact match, otherwise a language tag).
    by_stem: std::collections::HashMap<String, Vec<SubTrack>>,
}

impl SidecarIndex {
    /// Builds the index from all .ass/.srt/.vtt file names in a directory.
    pub fn build(sidecars: &[(String, u64)]) -> Self {
        let mut by_stem: std::collections::HashMap<String, Vec<SubTrack>> =
            std::collections::HashMap::new();
        for (name, size) in sidecars {
            let Some((base, ext_raw)) = name.rsplit_once('.') else { continue };
            let Some(kind) = ext_kind(ext_raw) else { continue };
            let base_l = base.to_lowercase();
            // Exact base name: `<stem>.<ext>`.
            by_stem.entry(base_l.clone()).or_default().push(SubTrack {
                kind: kind.to_string(),
                label: String::new(),
                file: name.clone(),
                size: *size,
            });
            // Language-tagged variant: `<stem>.<label>.<ext>`; labels never contain dots.
            if let Some((stem_l, label)) = base_l.rsplit_once('.') {
                if !label.is_empty() && !label.contains('.') {
                    by_stem.entry(stem_l.to_string()).or_default().push(SubTrack {
                        kind: kind.to_string(),
                        label: label.to_string(),
                        file: name.clone(),
                        size: *size,
                    });
                }
            }
        }
        Self { by_stem }
    }
}

/// Collects subtitle tracks belonging to a video from every sidecar in the directory.
pub fn collect_subs(video_file_name: &str, index: &SidecarIndex) -> Vec<SubTrack> {
    let Some((stem, video_ext)) = video_file_name.rsplit_once('.') else { return vec![] };
    if stem.is_empty() {
        return vec![];
    }
    // Transcoded copies are written as `<stem>.transcoded.mp4` (or `.transcoded-<id>.mp4`), while
    // the sidecars keep the original `<stem>.ass` name. Strip the marker so danmaku/subtitles keep
    // matching their video after a conversion.
    let stem = match stem.rsplit_once(".transcoded") {
        Some((base, suffix)) if suffix.is_empty() || suffix.starts_with('-') => base,
        _ => stem,
    };
    let stem_l = stem.to_lowercase();
    let video_ext_l = video_ext.to_lowercase();
    let Some(candidates) = index.by_stem.get(&stem_l) else { return vec![] };
    let mut out: Vec<SubTrack> = Vec::new();
    for t in candidates {
        // A label equal to the video container ext (e.g. `<stem>.mp4.srt` for `<stem>.mp4`) is not a language tag.
        if !t.label.is_empty() && t.label == video_ext_l {
            continue;
        }
        out.push(t.clone());
    }
    out.sort_by(|a, b| {
        (kind_rank(&a.kind), &a.label, &a.file).cmp(&(kind_rank(&b.kind), &b.label, &b.file))
    });
    out.dedup_by(|a, b| a.file == b.file);
    out
}

fn ext_kind(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "ass" => Some("ass"),
        "srt" => Some("srt"),
        "vtt" => Some("vtt"),
        _ => None,
    }
}

/// Deserializes the subtitle list stored as JSON in the database (empty or invalid data means no subtitles).
pub fn parse_subs(json: &str) -> Vec<SubTrack> {
    if json.trim().is_empty() {
        return vec![];
    }
    serde_json::from_str::<Vec<SubTrack>>(json).unwrap_or_default()
}

/// Minimal SRT to WebVTT conversion: strip BOM, normalize newlines, replace timestamp commas
/// with dots, and add the WEBVTT header.
pub fn srt_to_vtt(raw: &str) -> String {
    let text = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut out = String::from("WEBVTT\n\n");
    for line in text.lines() {
        if line.contains("-->") {
            out.push_str(&line.replace(',', "."));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_basic_and_variants() {
        let sidecars: Vec<(String, u64)> = [
            ("a.mp4", 0u64),
            ("a.ass", 100),
            ("a.zh.ass", 200),
            ("a.en.srt", 50),
            ("a.vtt", 60),
            ("a.mp4.srt", 10),
            ("b.ass", 70),
        ]
        .iter()
        .map(|(s, n)| (s.to_string(), *n))
        .collect();
        let index = SidecarIndex::build(&sidecars);
        let t = collect_subs("a.mp4", &index);
        assert_eq!(t.len(), 4);
        assert_eq!(t[0], SubTrack { kind: "srt".into(), label: "en".into(), file: "a.en.srt".into(), size: 50 });
        assert_eq!(t[1], SubTrack { kind: "vtt".into(), label: "".into(), file: "a.vtt".into(), size: 60 });
        assert_eq!(t[2], SubTrack { kind: "ass".into(), label: "".into(), file: "a.ass".into(), size: 100 });
        assert_eq!(t[3], SubTrack { kind: "ass".into(), label: "zh".into(), file: "a.zh.ass".into(), size: 200 });
    }

    #[test]
    fn srt_to_vtt_converts_timestamps() {
        let srt = "1\r\n00:00:01,000 --> 00:00:02,500\r\n你好<br>世界\r\n";
        let vtt = srt_to_vtt(srt);
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:01.000 --> 00:00:02.500"));
        assert!(vtt.contains("你好<br>世界"));
    }
}
