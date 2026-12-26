// @feature hooks
// @spec docs/features/hooks.md
// @boundary webhook-headers: explicitly selected upstream signing profiles authenticate bounded HTTP content.
use anyhow::{ensure, Context, Result};
use axum::http::{header, uri::Authority, HeaderMap};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{digest, hmac, signature};
use serde::Deserialize;

const SIGNED_COMPONENTS: &str = r#"("@method" "@authority" "@path" "content-digest")"#;
const MAX_SIGNATURE_AGE_SECONDS: i64 = 300;
const FUTURE_SKEW_SECONDS: i64 = 30;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum SignatureKey {
    Github {
        secret: String,
    },
    Ed25519 {
        key_id: String,
        public_key: String,
        authority: String,
    },
}

pub(super) enum Verifier {
    Github(hmac::Key),
    Ed25519(Ed25519Profile),
}

pub(super) struct Ed25519Profile {
    key: signature::UnparsedPublicKey<Vec<u8>>,
    key_id: String,
    authority: String,
    path: String,
}

impl Verifier {
    pub(super) fn new(settings: SignatureKey, path: String) -> Result<Self> {
        match settings {
            SignatureKey::Github { secret } => {
                ensure!(
                    (32..=256).contains(&secret.len()),
                    "invalid GitHub webhook secret length"
                );
                Ok(Self::Github(hmac::Key::new(
                    hmac::HMAC_SHA256,
                    secret.as_bytes(),
                )))
            }
            SignatureKey::Ed25519 {
                key_id,
                public_key,
                authority,
            } => {
                let key = STANDARD
                    .decode(public_key)
                    .context("invalid webhook verification key")?;
                ensure!(key.len() == 32, "Ed25519 verification key must be 32 bytes");
                ensure!(
                    crate::automation_input::valid_name(&key_id),
                    "invalid webhook key identifier"
                );
                ensure!(
                    canonical_authority(&authority),
                    "invalid webhook signature authority"
                );
                Ok(Self::Ed25519(Ed25519Profile {
                    key: signature::UnparsedPublicKey::new(&signature::ED25519, key),
                    key_id,
                    authority,
                    path,
                }))
            }
        }
    }

    pub(super) fn verify(&self, headers: &HeaderMap, body: &[u8], now: i64) -> bool {
        match self {
            Self::Github(key) => verify_github(key, headers, body).is_some(),
            Self::Ed25519(profile) => profile.verify(headers, body, now).is_some(),
        }
    }
}

fn canonical_authority(value: &str) -> bool {
    let Ok(authority) = value.parse::<Authority>() else {
        return false;
    };
    !value.contains('@')
        && !value.bytes().any(|byte| byte.is_ascii_uppercase())
        && authority.port_u16() != Some(443)
}

fn verify_github(key: &hmac::Key, headers: &HeaderMap, body: &[u8]) -> Option<()> {
    let encoded = field(headers, "x-hub-signature-256")?.strip_prefix("sha256=")?;
    let mut mac = [0_u8; 32];
    if encoded.len() != mac.len() * 2 || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    for (index, pair) in encoded.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        mac[index] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    hmac::verify(key, body, &mac).ok()
}

fn field<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

impl Ed25519Profile {
    fn verify(&self, headers: &HeaderMap, body: &[u8], now: i64) -> Option<()> {
        let digest = content_digest(headers, body)?;
        let params = self.params(headers, now)?;
        let signed = signed_bytes(headers)?;
        let base = format!(
            "\"@method\": POST\n\"@authority\": {}\n\"@path\": {}\n\"content-digest\": {digest}\n\"@signature-params\": {params}",
            self.authority, self.path
        );
        self.key.verify(base.as_bytes(), &signed).ok()
    }

    fn params<'a>(&self, headers: &'a HeaderMap, now: i64) -> Option<&'a str> {
        (field(headers, header::HOST.as_str())? == self.authority).then_some(())?;
        let params = field(headers, "signature-input")?.strip_prefix("sig1=")?;
        self.fresh(params, now).then_some(params)
    }

    fn fresh(&self, params: &str, now: i64) -> bool {
        self.times(params).is_some_and(|(created, expires)| {
            created <= now + FUTURE_SKEW_SECONDS
                && now <= expires
                && expires
                    .checked_sub(created)
                    .is_some_and(|age| (1..=MAX_SIGNATURE_AGE_SECONDS).contains(&age))
        })
    }

    fn times(&self, params: &str) -> Option<(i64, i64)> {
        let prefix = format!("{SIGNED_COMPONENTS};created=");
        let (created, times) = params.strip_prefix(&prefix)?.split_once(";expires=")?;
        let suffix = format!(";keyid=\"{}\";alg=\"ed25519\"", self.key_id);
        let expires = times.strip_suffix(&suffix)?;
        timestamp(created).zip(timestamp(expires))
    }
}

fn content_digest(headers: &HeaderMap, body: &[u8]) -> Option<String> {
    let received = field(headers, "content-digest")?;
    let expected = STANDARD.encode(digest::digest(&digest::SHA256, body).as_ref());
    (received == format!("sha-256=:{expected}:")).then(|| received.to_owned())
}

fn signed_bytes(headers: &HeaderMap) -> Option<Vec<u8>> {
    let encoded = field(headers, "signature")?
        .strip_prefix("sig1=:")?
        .strip_suffix(':')?;
    STANDARD.decode(encoded).ok()
}

fn timestamp(text: &str) -> Option<i64> {
    let value: i64 = text.parse().ok()?;
    (value >= 0 && text == value.to_string()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_documented_sha256_vector() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"It's a Secret to Everybody");
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-hub-signature-256",
            "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17"
                .parse()
                .unwrap(),
        );
        assert!(verify_github(&key, &headers, b"Hello, World!").is_some());
        assert!(verify_github(&key, &headers, b"Goodbye, World!").is_none());
        headers.append("x-hub-signature-256", "sha256=one".parse().unwrap());
        assert!(verify_github(&key, &headers, b"Hello, World!").is_none());
    }
}
