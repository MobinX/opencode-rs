//! Project identity, matching TS packages/project.
//!
//! `id` is `sha1(origin)` where origin is:
//! - `git-remote:<normalized>` for git repos with a remote (normalized = host
//!   lowercased, path without leading/trailing slashes or `.git`)
//! - `directory:<absolute path>` otherwise
//! - `<gitdir>/opencode` file content, else the first root commit hash, else
//!   `global` when no usable origin exists.
use std::path::{Path, PathBuf};

use serde_json::Value;

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

pub fn resolve(root: &Path) -> String {
    let git_dir: Option<PathBuf> = git(root, &["rev-parse", "--absolute-git-dir"])
        .map(PathBuf::from);

    let gitdir = match git_dir {
        Some(d) => d,
        None => return hash(format!("directory:{}", root.display())),
    };

    if let Some(origin) = read_origin(&gitdir) {
        return hash(origin);
    }

    // marker file first, then the first root commit
    let marker = gitdir.join("opencode");
    if let Ok(id) = std::fs::read_to_string(&marker) {
        return id.trim().to_string();
    }
    if let Some(commit) = git(root, &["rev-list", "--max-parents=0", "HEAD"]) {
        return commit.lines().next().unwrap_or("global").to_string();
    }
    "global".to_string()
}

fn read_origin(gitdir: &Path) -> Option<String> {
    for name in ["config", "worktrees"] {
        let path = if name == "config" {
            gitdir.join("config")
        } else {
            gitdir.join(name)
        };
        let text = std::fs::read_to_string(&path).ok();
        if let Some(url) = text.and_then(|c| extract_remote_url(&c)) {
            return Some(format!("git-remote:{}", normalize_remote(&url)));
        }
        if name == "worktrees" {
            for entry in std::fs::read_dir(&path).ok()?.flatten() {
                let cfg = entry.path().join("gitdir");
                if let Ok(g) = std::fs::read_to_string(&cfg) {
                    let work_cfg = PathBuf::from(g.trim())
                        .parent()?
                        .join("config");
                    if let Ok(c) = std::fs::read_to_string(&work_cfg) {
                        if let Some(url) = extract_remote_url(&c) {
                            return Some(format!("git-remote:{}", normalize_remote(&url)));
                        }
                    }
                }
            }
        }
    }
    None
}

fn extract_remote_url(config: &str) -> Option<String> {
    let mut in_origin = false;
    for line in config.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_origin = l.replace(' ', "").contains("remote\"origin\"");
        } else if in_origin && l.starts_with("url") {
            if let Some((_, v)) = l.split_once('=') {
                let v = v.trim().trim_matches('"');
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

pub fn normalize_remote(url: &str) -> String {
    // scp-like git@host:path
    let (host, path) = match (url.find(':'), url.contains("://")) {
        (Some(i), false) if !url[..i].contains('/') => (
            url[..i].to_string(),
            url[i + 1..].trim_start_matches('/').to_string(),
        ),
        _ => {
            let s = url
                .split("://")
                .nth(1)
                .unwrap_or(url);
            match s.find('/') {
                Some(i) => (s[..i].to_string(), s[i + 1..].to_string()),
                None => (s.to_string(), String::new()),
            }
        }
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let path = path.trim_matches('/');
    let host = host.rsplit('@').next().unwrap_or(&host);
    format!("{}/{}", host.to_lowercase(), path)
}

pub fn hash(origin: String) -> String {
    sha1_hex(origin.as_bytes())
}

/// Minimal SHA-1 (same as TS `Hash.fast` via Bun's crypto).
fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let ml = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&ml.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    h.iter().map(|x| format!("{:08x}", x)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_matches_known() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha1_hex(b"git-remote:github.com/MobinX/Oryxa"),
            "db1b14028f996dfa9616828ec41bb33187f36955"
        );
        assert_eq!(
            hash("directory:/tmp/ts-regtest".to_string()),
            "4d0e7a8bdfb252083576e5148bfabdaaa67584a6"
        );
    }

    #[test]
    fn normalize() {
        assert_eq!(
            normalize_remote("git@github.com:MobinX/Oryxa.git"),
            "github.com/MobinX/Oryxa"
        );
        assert_eq!(
            normalize_remote("https://GitHub.com/User/Repo.GIT/"),
            "github.com/User/Repo.GIT"
        );
    }

    #[test]
    fn serde_value_roundtrip() {
        let v: Value = serde_json::from_str("{\"a\":1}").unwrap();
        assert!(v.is_object());
    }
}
