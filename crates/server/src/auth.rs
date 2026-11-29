//! Port of `packages/server/src/auth.ts`.
//!
//! Pairing links hand out HMAC-signed session tokens that are accepted in
//! place of the server password. Pure-Rust SHA-256/HMAC keeps this crate free
//! of a new dependency.

use crate::wire;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256(input: &[u8]) -> [u8; 32] {
    let mut h = [
        0x6a09e667u32, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut message = input.to_vec();
    let bit_len = (message.len() as u64) * 8;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (index, word) in w[..16].iter_mut().enumerate() {
            let offset = index * 4;
            *word = u32::from_be_bytes([chunk[offset], chunk[offset + 1], chunk[offset + 2], chunk[offset + 3]]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7) ^ w[index - 15].rotate_right(18) ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17) ^ w[index - 2].rotate_right(19) ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(majority);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h = [
            h[0].wrapping_add(a), h[1].wrapping_add(b), h[2].wrapping_add(c), h[3].wrapping_add(d),
            h[4].wrapping_add(e), h[5].wrapping_add(f), h[6].wrapping_add(g), h[7].wrapping_add(hh),
        ];
    }
    let mut output = [0u8; 32];
    for (index, word) in h.iter().enumerate() {
        output[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    output
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        key_block[..32].copy_from_slice(&sha256(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let inner: Vec<u8> = key_block
        .iter()
        .map(|byte| byte ^ 0x36)
        .chain(data.iter().copied())
        .collect();
    let outer: Vec<u8> = key_block
        .iter()
        .map(|byte| byte ^ 0x5c)
        .chain(sha256(&inner))
        .collect();
    sha256(&outer)
}

pub const SESSION_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

fn sign(password: &str, payload: &str) -> String {
    let key = hmac_sha256(password.as_bytes(), b"opencode-session-v1");
    let signature = hmac_sha256(&key, payload.as_bytes());
    wire::base64url_encode(&signature)
}

/// `ServerAuth.issueSession` — `<expiry seconds>.<base64url signature>`.
pub fn issue_session(password: &str, now_ms: i64) -> String {
    let expires = now_ms / 1000 + SESSION_TTL_SECONDS;
    format!("{expires}.{}", sign(password, &expires.to_string()))
}

/// `ServerAuth.verifySession` — expired or malformed tokens are rejected.
pub fn verify_session(token: &str, password: &str, now_ms: i64) -> bool {
    let Some((expires, signature)) = token.split_once('.') else {
        return false;
    };
    if !signature.contains('.') && expires.parse::<i64>().is_ok() {
        let expires: i64 = expires.parse().unwrap_or_default();
        if expires * 1000 <= now_ms {
            return false;
        }
        let expected = sign(password, &expires.to_string());
        return constant_time_eq(signature.as_bytes(), expected.as_bytes());
    }
    false
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in a.iter().zip(b) {
        difference |= left ^ right;
    }
    difference == 0
}

/// Basic `opencode:<password>` or a signed session token.
pub fn authorized(header: Option<&str>, password: &str) -> bool {
    authorized_at(header, password, opencode_util::now_ms())
}

pub fn authorized_at(header: Option<&str>, password: &str, now_ms: i64) -> bool {
    let Some(header) = header else {
        return false;
    };
    if let Some(encoded) = header.strip_prefix("Basic ").or_else(|| header.strip_prefix("basic ")) {
        return wire::base64_decode(encoded.trim())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|decoded| decoded == format!("opencode:{password}"))
            .unwrap_or(false);
    }
    if let Some(token) = header.strip_prefix("Bearer ").or_else(|| header.strip_prefix("bearer ")) {
        let token = token.trim();
        return token == password || verify_session(token, password, now_ms);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sha256_vector() {
        assert_eq!(
            sha256(b"abc"),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22, 0x23,
                0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad,
            ]
        );
    }

    #[test]
    fn session_token_roundtrip() {
        let token = issue_session("secret", 1_700_000_000_000);
        assert!(verify_session(&token, "secret", 1_700_000_000_000));
        assert!(!verify_session(&token, "other", 1_700_000_000_000));
        assert!(!verify_session(&token, "secret", 1_700_000_000_000 + SESSION_TTL_SECONDS * 1000));
        assert!(authorized_at(Some("Basic b3BlbmNvZGU6c2VjcmV0"), "secret", 1_700_000_000_000));
        assert!(authorized_at(Some(&format!("Bearer {token}")), "secret", 1_700_000_000_000));
    }
}
