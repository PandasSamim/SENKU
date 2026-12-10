//! User, password and privilege layer of the catalog.

use crate::catalog::schema::now_string;
use crate::error::{Result, SenkuError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A catalog user.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub salt: String,
    pub is_admin: bool,
    pub role: String,
    pub created_at: String,
}

impl User {
    pub fn verify_password(&self, password: &str) -> bool {
        let candidate = hash_password(&self.salt, password);
        constant_time_eq(&candidate, &self.password_hash)
    }

    pub fn is_admin(&self) -> bool {
        self.is_admin || self.role.eq_ignore_ascii_case("DBA")
    }
}

/// SHA-256(salt + ":" + password) as lowercase hex.
pub fn hash_password(salt: &str, password: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    to_hex(&hasher.finalize())
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.as_bytes().iter().zip(b.as_bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Salt generator without an external RNG dependency.
pub fn make_salt(username: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{:x}{:x}{:x}", nanos, c, username.len())
}

/// An access privilege.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Privilege {
    Select,
    Insert,
    Update,
    Delete,
    Create,
    Drop,
    Alter,
    All,
}

impl Privilege {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "SELECT" | "READ" => Some(Privilege::Select),
            "INSERT" | "WRITE" => Some(Privilege::Insert),
            "UPDATE" => Some(Privilege::Update),
            "DELETE" => Some(Privilege::Delete),
            "CREATE" => Some(Privilege::Create),
            "DROP" => Some(Privilege::Drop),
            "ALTER" => Some(Privilege::Alter),
            "ALL" | "ALL PRIVILEGES" => Some(Privilege::All),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Privilege::Select => "SELECT",
            Privilege::Insert => "INSERT",
            Privilege::Update => "UPDATE",
            Privilege::Delete => "DELETE",
            Privilege::Create => "CREATE",
            Privilege::Drop => "DROP",
            Privilege::Alter => "ALTER",
            Privilege::All => "ALL",
        }
    }

    pub fn covers(self, other: Privilege) -> bool {
        self == Privilege::All || self == other
    }
}

/// A grant of one privilege on one object (or `*`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Grant {
    pub grantee: String,
    pub object: String,
    pub privilege: Privilege,
    pub grant_option: bool,
    pub granted_by: String,
}

/// Create a user record (password hashed at rest).
pub fn new_user(id: i64, username: &str, password: &str, is_admin: bool, role: &str) -> User {
    let salt = make_salt(username);
    User {
        id,
        username: username.to_string(),
        password_hash: hash_password(&salt, password),
        salt,
        is_admin,
        role: role.to_string(),
        created_at: now_string(),
    }
}

/// Validate a username/password pair before creating a user.
pub fn validate_credentials(username: &str, password: &str) -> Result<()> {
    if username.trim().is_empty() {
        return Err(SenkuError::Auth("username must not be empty".into()));
    }
    if username.chars().any(|c| c.is_whitespace()) {
        return Err(SenkuError::Auth(
            "username must not contain whitespace".into(),
        ));
    }
    if password.len() < 3 {
        return Err(SenkuError::Auth(
            "password must be at least 3 characters".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_salted_and_verifiable() {
        let a = new_user(1, "alice", "secret", false, "USER");
        let b = new_user(2, "bob", "secret", false, "USER");
        assert_ne!(a.password_hash, b.password_hash);
        assert!(a.verify_password("secret"));
        assert!(!a.verify_password("Secret"));
        assert!(a.password_hash.len() == 64);
    }

    #[test]
    fn privilege_covers_and_parses() {
        assert!(Privilege::All.covers(Privilege::Select));
        assert!(!Privilege::Select.covers(Privilege::Insert));
        assert_eq!(Privilege::parse("update"), Some(Privilege::Update));
        assert!(Privilege::parse("nonsense").is_none());
    }
}
