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

/// Collects subtitle tracks belonging to a video from the sidecar file names in its directory.
/// `sidecars`: all .ass/.srt/.vtt file names in the directory.
pub fn collect_subs(video_file_name: &str, sidecars: &[String], ass_enabled: bool) -> Vec<SubTrack> {
    let Some((stem, video_ext)) = video_file_name.rsplit_once('.') else { return vec![] };
    if stem.is_empty() {
        return vec![];
    }
    let stem_l = stem.to_lowercase();
    let video_ext_l = video_ext.to_lowercase();
    let prefix = format!("{stem_l}.");
    let mut out: Vec<SubTrack> = Vec::new();
    for name in sidecars {
        let Some((base, ext_raw)) = name.rsplit_once('.') else { continue };
        let kind = match ext_raw.to_ascii_lowercase().as_str() {
            "ass" => "ass",
            "srt" => "srt",
            "vtt" => "vtt",
            _ => continue,
        };
        if kind == "ass" && !ass_enabled {
            continue;
        }
        let base_l = base.to_lowercase();
        let label = if base_l == stem_l {
            String::new()
        } else if let Some(rest) = base_l.strip_prefix(&prefix) {
            // Names such as a.mp4.srt (containing a video extension or multiple dots) are not treated as language tags.
            if rest.is_empty() || rest.contains('.') || rest == video_ext_l {
                continue;
            }
            rest.to_string()
        } else {
            continue;
        };
        out.push(SubTrack { kind: kind.to_string(), label, file: name.clone() });
    }
    out.sort_by(|a, b| {
        (kind_rank(&a.kind), &a.label, &a.file).cmp(&(kind_rank(&b.kind), &b.label, &b.file))
    });
    out.dedup_by(|a, b| a.file == b.file);
    out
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
        let sidecars: Vec<String> = [
            "a.mp4", "a.ass", "a.zh.ass", "a.en.srt", "a.vtt", "a.mp4.srt", "b.ass",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let t = collect_subs("a.mp4", &sidecars, true);
        assert_eq!(t.len(), 4);
        assert_eq!(t[0], SubTrack { kind: "srt".into(), label: "en".into(), file: "a.en.srt".into() });
        assert_eq!(t[1], SubTrack { kind: "vtt".into(), label: "".into(), file: "a.vtt".into() });
        assert_eq!(t[2], SubTrack { kind: "ass".into(), label: "".into(), file: "a.ass".into() });
        assert_eq!(t[3], SubTrack { kind: "ass".into(), label: "zh".into(), file: "a.zh.ass".into() });
    }

    #[test]
    fn collect_respects_ass_toggle() {
        let sidecars: Vec<String> = ["a.mp4", "a.ass", "a.srt"].iter().map(|s| s.to_string()).collect();
        let t = collect_subs("a.mp4", &sidecars, false);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].kind, "srt");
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
