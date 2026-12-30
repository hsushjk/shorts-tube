//! Authentication: Argon2 password hashing, session tokens, and cookie parsing.

use crate::db::{Db, User};
use anyhow::Result;
use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rand::RngCore;

pub const SESSION_COOKIE: &str = "st_session";
const SESSION_TTL_DAYS: i64 = 30;

pub fn hash_password(pw: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("哈希密码失败: {e}"))?;
    Ok(hash.to_string())
}

pub fn verify_password(pw: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else { return false };
    Argon2::default().verify_password(pw.as_bytes(), &parsed).is_ok()
}

pub fn new_token() -> String {
    let mut buf = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Extracts the session token from the Cookie header.
pub fn session_token(cookie_header: Option<&str>) -> Option<String> {
    let raw = cookie_header?;
    for part in raw.split(';') {
        let kv = part.trim();
        if let Some(rest) = kv.strip_prefix(&format!("{SESSION_COOKIE}=")) {
            return Some(rest.to_string());
        }
    }
    None
}

pub fn resolve_user(db: &Db, cookie_header: Option<&str>, bearer: Option<&str>) -> Option<User> {
    let token = bearer.map(|s| s.to_string()).or_else(|| session_token(cookie_header))?;
    db.user_for_session(&token).ok().flatten()
}

pub fn login(db: &Db, username: &str, password: &str) -> Result<(User, String)> {
    let Some((user, hash)) = db.find_user_by_name(username)? else {
        // Run an equivalent Argon2 check for unknown users to prevent timing-based enumeration.
        static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let dummy = DUMMY.get_or_init(|| hash_password("timing-equalizer").unwrap_or_default());
        let _ = verify_password(password, dummy);
        return Err(anyhow::anyhow!("用户名或密码错误"));
    };
    if !verify_password(password, &hash) {
        return Err(anyhow::anyhow!("用户名或密码错误"));
    }
    let token = new_token();
    db.create_session(&token, user.id, SESSION_TTL_DAYS)?;
    Ok((user, token))
}

pub fn register(db: &Db, username: &str, password: &str) -> Result<(User, String)> {
    let name = username.trim();
    let name_len = name.chars().count();
    if !(2..=24).contains(&name_len) {
        return Err(anyhow::anyhow!("用户名长度需在 2-24 个字符之间"));
    }
    if password.chars().count() < 6 {
        return Err(anyhow::anyhow!("密码至少 6 位"));
    }
    if db.find_user_by_name(name)?.is_some() {
        return Err(anyhow::anyhow!("用户名已存在"));
    }
    // The first registered account becomes the administrator; the check runs in the
    // same INSERT so two concurrent registrations cannot both become admin.
    let hash = hash_password(password)?;
    let (id, _role) = db.create_user_auto_role(name, &hash)?;
    let user = db.find_user_by_id(id)?.ok_or_else(|| anyhow::anyhow!("创建用户失败"))?;
    let token = new_token();
    db.create_session(&token, user.id, SESSION_TTL_DAYS)?;
    Ok((user, token))
}

pub fn is_admin(user: &User) -> bool { user.role == "admin" }
