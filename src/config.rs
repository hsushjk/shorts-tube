//! Configuration loading for server, branding, libraries, and media.
//! All values come from config.toml; branding changes do not require recompilation.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Config {
    #[serde(default)]
    pub server: Server,
    #[serde(default)]
    pub branding: Branding,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub media: Media,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Server {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Data directory (SQLite, thumbnails, uploaded brand assets). Defaults to ./data.
    #[serde(default = "default_data_dir")]
    pub data_dir: String,
    /// Trust X-Forwarded-For from a reverse proxy so rate limiting uses the real client IP.
    /// Enable only behind a trusted proxy; keep false for direct exposure.
    #[serde(default)]
    pub trust_proxy: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Branding {
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub logo: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Library {
    pub id: String,
    pub name: String,
    pub path: String,
    /// Allowed usernames. Empty = all signed-in users; administrators always have access.
    #[serde(default)]
    pub allowed_users: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Media {
    #[serde(default = "default_exts")]
    pub extensions: Vec<String>,
    #[serde(default = "default_thumb_width")]
    pub thumb_width: u32,
    #[serde(default = "default_thumb_workers")]
    pub thumb_workers: usize,
    #[serde(default = "default_ass")]
    pub ass_enabled: bool,
    /// Pre-transcoding: files the browser cannot play are converted in the background instead of
    /// being served on demand. Include the extra container extensions in `extensions` when enabled.
    #[serde(default)]
    pub transcode: bool,
    /// Maximum output height in pixels for converted video (default: 720).
    #[serde(default = "default_transcode_height")]
    pub transcode_height: u32,
    /// Conversion schedule: "immediate" converts as soon as a file is scanned, "idle" only inside
    /// the window below. Default: idle.
    #[serde(default = "default_transcode_mode")]
    pub transcode_mode: String,
    /// Start of the idle window, local time as HH:MM (default: 02:00).
    #[serde(default = "default_transcode_start")]
    pub transcode_start: String,
    /// End of the idle window, local time as HH:MM (default: 06:00). A window whose start is later
    /// than its end wraps over midnight.
    #[serde(default = "default_transcode_end")]
    pub transcode_end: String,
    /// Replace the source file after conversion instead of writing a `.transcoded.mp4` copy next to it.
    #[serde(default)]
    pub transcode_overwrite: bool,
}

fn default_host() -> String { "0.0.0.0".into() }
fn default_port() -> u16 { 7879 }
fn default_data_dir() -> String { "data".into() }
fn default_name() -> String { "Shorts Tube".into() }
fn default_thumb_width() -> u32 { 480 }
fn default_thumb_workers() -> usize { 2 }
fn default_ass() -> bool { true }
fn default_transcode_height() -> u32 { 720 }
fn default_transcode_mode() -> String { "idle".into() }
fn default_transcode_start() -> String { "02:00".into() }
fn default_transcode_end() -> String { "06:00".into() }
fn default_exts() -> Vec<String> {
    // Browser-playable containers plus common containers available with on-demand transcoding.
    [
        "mp4", "m4v", "webm", "mov", "mkv", "avi", "flv", "ts", "m2ts", "mpg", "mpeg", "wmv",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

impl Default for Server {
    fn default() -> Self {
        Server {
            host: default_host(),
            port: default_port(),
            data_dir: default_data_dir(),
            trust_proxy: false,
        }
    }
}
impl Default for Branding {
    fn default() -> Self {
        Branding {
            name: default_name(),
            tagline: String::new(),
            logo: String::new(),
            icon: String::new(),
        }
    }
}
impl Default for Media {
    fn default() -> Self {
        Media {
            extensions: default_exts(),
            thumb_width: default_thumb_width(),
            thumb_workers: default_thumb_workers(),
            ass_enabled: default_ass(),
            transcode: false,
            transcode_height: default_transcode_height(),
            transcode_mode: default_transcode_mode(),
            transcode_start: default_transcode_start(),
            transcode_end: default_transcode_end(),
            transcode_overwrite: false,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("读取配置 {} 失败: {e}", path.display()))?;
        let cfg: Config = toml::from_str(&raw)
            .map_err(|e| anyhow::anyhow!("解析配置 {} 失败: {e}", path.display()))?;
        Ok(cfg)
    }

    pub fn data_dir(&self) -> PathBuf { PathBuf::from(&self.server.data_dir) }

    /// Writes config.toml back atomically while preserving comments and layout.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let existing = std::fs::read_to_string(path).unwrap_or_default();
        let mut doc: toml_edit::DocumentMut = existing
            .parse()
            .map_err(|e| anyhow::anyhow!("解析配置失败: {e}"))?;
        {
            let srv = doc
                .entry("server")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
            let t = srv
                .as_table_mut()
                .ok_or_else(|| anyhow::anyhow!("server 配置不是表"))?;
            t["host"] = toml_edit::value(self.server.host.clone());
            t["port"] = toml_edit::value(self.server.port as i64);
            if t.contains_key("data_dir") || self.server.data_dir != default_data_dir() {
                t["data_dir"] = toml_edit::value(self.server.data_dir.clone());
            }
            t["trust_proxy"] = toml_edit::value(self.server.trust_proxy);
        }
        let media_present = doc.get("media").is_some();
        if media_present
            || self.media.extensions != default_exts()
            || self.media.transcode
            || self.media.transcode_height != default_transcode_height()
            || self.media.transcode_mode != default_transcode_mode()
            || self.media.transcode_start != default_transcode_start()
            || self.media.transcode_end != default_transcode_end()
            || self.media.transcode_overwrite
        {
            let media = doc
                .entry("media")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
            let m = media
                .as_table_mut()
                .ok_or_else(|| anyhow::anyhow!("media 配置不是表"))?;
            let mut arr = toml_edit::Array::new();
            for ext in &self.media.extensions {
                arr.push(ext.clone());
            }
            m["extensions"] = toml_edit::value(arr);
            m["transcode"] = toml_edit::value(self.media.transcode);
            m["transcode_height"] = toml_edit::value(self.media.transcode_height as i64);
            m["transcode_mode"] = toml_edit::value(self.media.transcode_mode.clone());
            m["transcode_start"] = toml_edit::value(self.media.transcode_start.clone());
            m["transcode_end"] = toml_edit::value(self.media.transcode_end.clone());
            m["transcode_overwrite"] = toml_edit::value(self.media.transcode_overwrite);
        }
        if doc.get("branding").is_some() || !self.branding.tagline.is_empty() {
            let branding = doc
                .entry("branding")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
            let b = branding
                .as_table_mut()
                .ok_or_else(|| anyhow::anyhow!("branding 配置不是表"))?;
            b["tagline"] = toml_edit::value(self.branding.tagline.clone());
        }
        {
            let mut old: Vec<toml_edit::Table> = doc
                .get("libraries")
                .and_then(|i| i.as_array_of_tables())
                .map(|a| a.iter().cloned().collect())
                .unwrap_or_default();
            let mut aot = toml_edit::ArrayOfTables::new();
            for lib in &self.libraries {
                let mut table = old
                    .iter()
                    .position(|t| t.get("id").and_then(|v| v.as_str()) == Some(lib.id.as_str()))
                    .map(|i| old.remove(i))
                    .unwrap_or_else(toml_edit::Table::new);
                table["id"] = toml_edit::value(lib.id.clone());
                table["name"] = toml_edit::value(lib.name.clone());
                table["path"] = toml_edit::value(lib.path.clone());
                let mut arr = toml_edit::Array::new();
                for u in &lib.allowed_users {
                    arr.push(u.clone());
                }
                table["allowed_users"] = toml_edit::value(arr);
                aot.push(table);
            }
            doc["libraries"] = toml_edit::Item::ArrayOfTables(aot);
        }
        let text = doc.to_string();
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn accepted_ext(&self, ext: &str) -> bool {
        let e = ext.to_ascii_lowercase();
        self.media.extensions.iter().any(|x| x.eq_ignore_ascii_case(&e))
    }
}
