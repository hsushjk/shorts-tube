//! Configuration loading for server, branding, libraries, and media.
//! All values come from config.toml; branding changes do not require recompilation.

use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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
    #[serde(default)]
    pub logging: Logging,
}

/// Optional on-disk logging. Off by default: logs stay in memory only.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Logging {
    /// Write pipeline and activity logs to JSON lines under `<data_dir>/<dir>`.
    #[serde(default)]
    pub enabled: bool,
    /// Subdirectory of data_dir (created on demand; must not be an absolute path or contain `..`).
    #[serde(default = "default_log_dir")]
    pub dir: String,
    /// Rotate a log file once it would exceed this size (bytes, 4 KiB..1 GiB).
    #[serde(default = "default_log_max_bytes")]
    pub max_file_bytes: u64,
    /// Number of files kept per log kind (current + rotated backups, 1..50).
    #[serde(default = "default_log_max_files")]
    pub max_files: usize,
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
    /// Pre-transcoding output height in pixels (mandatory pre-processing cannot be disabled).
    #[serde(default = "default_transcode_height")]
    pub transcode_height: u32,
    /// Replace the original file after pre-transcoding instead of writing a `.transcoded.mp4` copy.
    #[serde(default)]
    pub transcode_overwrite: bool,
    /// Passive automatic scan window (local time, HH:MM). Runs only when nobody is using the service.
    #[serde(default = "default_idle_scan_start")]
    pub idle_scan_start: String,
    #[serde(default = "default_idle_scan_end")]
    pub idle_scan_end: String,
    /// Whether the passive idle-time auto scan is enabled (on by default; can be turned off).
    #[serde(default = "default_idle_scan_enabled")]
    pub idle_scan_enabled: bool,
}

fn default_host() -> String { "0.0.0.0".into() }
fn default_port() -> u16 { 7879 }
fn default_data_dir() -> String { "data".into() }
fn default_name() -> String { "Shorts Tube".into() }
fn default_thumb_width() -> u32 { 480 }
fn default_thumb_workers() -> usize { 2 }
fn default_transcode_height() -> u32 { 720 }
fn default_idle_scan_enabled() -> bool { true }
fn default_idle_scan_start() -> String { "02:00".into() }
fn default_idle_scan_end() -> String { "06:00".into() }
fn default_log_dir() -> String { "logs".into() }
fn default_log_max_bytes() -> u64 { 2 * 1024 * 1024 }
fn default_log_max_files() -> usize { 5 }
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
impl Default for Logging {
    fn default() -> Self {
        Logging {
            enabled: false,
            dir: default_log_dir(),
            max_file_bytes: default_log_max_bytes(),
            max_files: default_log_max_files(),
        }
    }
}

impl Logging {
    pub fn file_options(&self) -> crate::logs::FileLogOptions {
        crate::logs::FileLogOptions {
            enabled: self.enabled,
            dir: PathBuf::from(self.dir.trim()),
            max_file_bytes: self.max_file_bytes,
            max_files: self.max_files,
        }
    }
}

impl Default for Media {
    fn default() -> Self {
        Media {
            extensions: default_exts(),
            thumb_width: default_thumb_width(),
            thumb_workers: default_thumb_workers(),
            transcode_height: default_transcode_height(),
            transcode_overwrite: false,
            idle_scan_start: default_idle_scan_start(),
            idle_scan_end: default_idle_scan_end(),
            idle_scan_enabled: default_idle_scan_enabled(),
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
            || self.media.thumb_width != default_thumb_width()
            || self.media.thumb_workers != default_thumb_workers()
            || self.media.transcode_height != default_transcode_height()
            || self.media.transcode_overwrite
            || self.media.idle_scan_start != default_idle_scan_start()
            || self.media.idle_scan_end != default_idle_scan_end()
            || !self.media.idle_scan_enabled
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
            m["thumb_width"] = toml_edit::value(self.media.thumb_width as i64);
            m["thumb_workers"] = toml_edit::value(self.media.thumb_workers as i64);
            m["transcode_height"] = toml_edit::value(self.media.transcode_height as i64);
            m["transcode_overwrite"] = toml_edit::value(self.media.transcode_overwrite);
            m["idle_scan_start"] = toml_edit::value(self.media.idle_scan_start.clone());
            m["idle_scan_end"] = toml_edit::value(self.media.idle_scan_end.clone());
            m["idle_scan_enabled"] = toml_edit::value(self.media.idle_scan_enabled);
            // Drop legacy switch fields: pre-processing is mandatory and cannot be disabled.
            m.remove("transcode");
            m.remove("transcode_mode");
            m.remove("transcode_start");
            m.remove("transcode_end");
            m.remove("ass_enabled");
        }
        if doc.get("logging").is_some()
            || self.logging.enabled
            || self.logging.dir != default_log_dir()
            || self.logging.max_file_bytes != default_log_max_bytes()
            || self.logging.max_files != default_log_max_files()
        {
            let logging = doc
                .entry("logging")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
            let l = logging
                .as_table_mut()
                .ok_or_else(|| anyhow::anyhow!("logging 配置不是表"))?;
            l["enabled"] = toml_edit::value(self.logging.enabled);
            l["dir"] = toml_edit::value(self.logging.dir.clone());
            l["max_file_bytes"] = toml_edit::value(self.logging.max_file_bytes as i64);
            l["max_files"] = toml_edit::value(self.logging.max_files as i64);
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
        Ok(write_atomic(path, &text)?)
    }

    /// Reject obviously broken values before they reach disk. Returns a user-facing
    /// message so the admin page can show it instead of a generic 500.
    pub fn validate(&self) -> Result<(), String> {
        if self.server.data_dir.trim().is_empty() {
            return Err("数据目录不能为空".into());
        }
        if self.media.extensions.is_empty() {
            return Err("媒体扩展名列表不能为空".into());
        }
        if !(16..=4096).contains(&self.media.thumb_width) {
            return Err(format!("封面宽度需在 16-4096 之间（当前 {}）", self.media.thumb_width));
        }
        if !(1..=8).contains(&self.media.thumb_workers) {
            return Err(format!("封面线程数需在 1-8 之间（当前 {}）", self.media.thumb_workers));
        }
        if self.media.transcode_height != 0 && !(144..=4320).contains(&self.media.transcode_height) {
            return Err(format!("转码高度需为 0 或 144-4320（当前 {}）", self.media.transcode_height));
        }
        for (label, v) in [
            ("自动扫描开始", &self.media.idle_scan_start),
            ("自动扫描结束", &self.media.idle_scan_end),
        ] {
            if chrono::NaiveTime::parse_from_str(v.trim(), "%H:%M").is_err() {
                return Err(format!("{label}时间需为 HH:MM（当前 {v}）"));
            }
        }
        let dir = self.logging.dir.trim();
        if dir.is_empty() || Path::new(dir).is_absolute()
            || dir.split(['/', '\\']).any(|seg| seg == "..")
        {
            return Err("日志目录需为数据目录下的相对路径，且不能包含 ..".into());
        }
        if !(4096..=1024 * 1024 * 1024).contains(&self.logging.max_file_bytes) {
            return Err("单个日志文件上限需在 4 KiB 到 1 GiB 之间".into());
        }
        if !(1..=50).contains(&self.logging.max_files) {
            return Err("日志文件保留数量需在 1-50 之间".into());
        }
        let mut seen = std::collections::HashSet::new();
        for lib in &self.libraries {
            if lib.id.trim().is_empty() || lib.name.trim().is_empty() || lib.path.trim().is_empty() {
                return Err("媒体库的 id、名称、路径都不能为空".into());
            }
            if !seen.insert(lib.id.as_str()) {
                return Err(format!("媒体库 id 重复：{}", lib.id));
            }
        }
        Ok(())
    }
}

/// Counter for unique temp file names so two concurrent saves never share a file.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Write `text` to `path` atomically: unique temp file -> fsync -> rename -> fsync dir.
/// A crash or power loss therefore leaves either the old file or the new file, never
/// a truncated one, and concurrent saves cannot interleave.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let stem = path.file_name().and_then(|s| s.to_str()).unwrap_or("config.toml");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{stem}.{}.{}.tmp", std::process::id(), seq));
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

impl Config {
    pub fn accepted_ext(&self, ext: &str) -> bool {
        let e = ext.to_ascii_lowercase();
        self.media.extensions.iter().any(|x| x.eq_ignore_ascii_case(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logging_section_roundtrips_enabled_and_disabled() {
        let p = std::env::temp_dir().join(format!("shortstube-cfg-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&p);
        std::fs::write(&p, "[server]\nhost = \"0.0.0.0\"\nport = 1234\ndata_dir = \"data\"\n").unwrap();
        let mut cfg = Config::load(&p).unwrap();
        assert!(!cfg.logging.enabled);
        cfg.logging.enabled = true;
        cfg.save(&p).unwrap();
        let loaded = Config::load(&p).unwrap();
        assert!(loaded.logging.enabled, "enabled must persist");
        // Turning it back off must be written even though [logging] now has non-default keys.
        let mut cfg2 = loaded;
        cfg2.logging.enabled = false;
        cfg2.save(&p).unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains("enabled = false"), "disabled flag must be written back: {raw}");
        // Existing keys not managed by logging are untouched.
        assert!(raw.contains("data_dir = \"data\""));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn main_config_validate_rejects_bad_logging_dir() {
        // The startup path (main.rs) calls validate(); a hand-edited bad dir must be rejected.
        let mut cfg = Config::default();
        cfg.logging.dir = "../../etc".into();
        assert!(cfg.validate().is_err());
        cfg.logging.dir = "logs".into();
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn logging_validation_rejects_bad_dir_and_limits() {
        let mut cfg = Config::default();
        cfg.logging.dir = "../escape".into();
        assert!(cfg.validate().is_err());
        cfg.logging.dir = "/etc".into();
        assert!(cfg.validate().is_err());
        cfg.logging.dir = "logs".into();
        cfg.logging.max_file_bytes = 100;
        assert!(cfg.validate().is_err());
        cfg.logging.max_file_bytes = default_log_max_bytes();
        cfg.logging.max_files = 100;
        assert!(cfg.validate().is_err());
        cfg.logging.max_files = 5;
        assert!(cfg.validate().is_ok());
    }
}
