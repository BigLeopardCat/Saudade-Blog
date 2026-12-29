//! Validate signing secrets before accepting traffic or connecting to the database.

const MIN_SECRET_BYTES: usize = 32;
const MIN_DISTINCT_BYTES: usize = 10;
const MIN_SHANNON_BITS_PER_BYTE: f64 = 3.0;

fn shannon_entropy_bits(bytes: &[u8]) -> (usize, f64) {
    if bytes.is_empty() {
        return (0, 0.0);
    }
    let mut counts = [0usize; 256];
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let len = bytes.len() as f64;
    let mut distinct = 0usize;
    let mut entropy = 0.0f64;
    for &c in &counts {
        if c > 0 {
            distinct += 1;
            let p = (c as f64) / len;
            entropy -= p * p.log2();
        }
    }
    (distinct, entropy)
}

pub fn validate(value: Option<&str>) -> Result<(), &'static str> {
    let key = value.ok_or("missing signing key")?;
    let lower = key.to_ascii_lowercase();
    let bytes = key.as_bytes();
    if key.trim() != key
        || bytes.len() < MIN_SECRET_BYTES
        || key.chars().all(char::is_whitespace)
        || [
            "请换成",
            "改成你的",
            "change-me",
            "changeme",
            "change_this",
            "your-secret",
            "your_jwt_secret",
        ]
        .iter()
        .any(|v| lower.contains(v))
    {
        return Err("invalid signing key");
    }
    let (distinct, entropy) = shannon_entropy_bits(bytes);
    if distinct < MIN_DISTINCT_BYTES || entropy < MIN_SHANNON_BITS_PER_BYTE {
        return Err("signing key has insufficient entropy");
    }
    Ok(())
}

/// Validate `JWT_SECRET` (mandatory) and every enabled domain signing secret at startup.
pub fn validate_all_enabled() -> Result<(), String> {
    validate(std::env::var("JWT_SECRET").ok().as_deref()).map_err(|err| {
        format!(
            "JWT_SECRET validation failed ({err}): must be a private random key of at least 32 bytes"
        )
    })?;
    for var in [
        "BLOG_DELEGATION_SECRET",
        "AGENT_ASSERTION_SECRET",
        "RUN_SETTLE_SECRET",
        "RAG_WEBHOOK_SECRET",
        "MCP_MINT_SECRET",
        "INTERNAL_MESSAGE_SECRET",
        "DEVICE_SIGNING_SECRET",
    ] {
        if let Ok(val) = std::env::var(var) {
            if !val.trim().is_empty() {
                validate(Some(val.as_str())).map_err(|err| {
                    format!(
                        "{var} validation failed ({err}): must be a private random key of at least 32 bytes"
                    )
                })?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_short_low_entropy_and_published_templates() {
        for key in [
            None,
            Some(""),
            Some("short"),
            Some("                                "),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            Some("abababababababababababababababab"),
            Some("12345678123456781234567812345678"),
            Some("请换成一串随机字符"),
            Some("change-me-to-a-private-random-secret"),
            Some(" your-secret-key-with-more-than-32-bytes"),
        ] {
            assert!(validate(key).is_err(), "expected error for {key:?}");
        }
        assert!(validate(Some("f18c4218cf7e40888958d8cfc85e2419")).is_ok());
        assert!(validate(Some("私有测试密钥仅用于测试勿复用")).is_ok());
    }
}
