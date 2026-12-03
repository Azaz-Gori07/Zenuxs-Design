//! Clerk RS256 JWKS JWT verification for `figcraft-server`.
//!
//! Verifies Clerk session JWTs against the Clerk instance's public JWKS (`/.well-known/jwks.json`)
//! without embedding any Clerk secret keys in the binary or client bundles.

use std::time::{Duration, Instant};

use base64::Engine as _;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde_json::Value;

/// Selected Clerk application (`sycnui`, `app_3Mxw9iBnXSzpoihgl3lI6E0se53`).
pub const DEFAULT_CLERK_ISSUER: &str = "https://amazing-lab-9143.clerk.accounts.dev";
/// Public publishable key (`app_3Mxw9iBnXSzpoihgl3lI6E0se53` development instance).
pub const DEFAULT_CLERK_PUBLISHABLE_KEY: &str = "pk_test_YW1hemluZy1sYWItOTE0My5jbGVyay5hY2NvdW50cy5kZXYk";

const JWKS_TTL: Duration = Duration::from_secs(600);
const CLOCK_SKEW_SECS: i64 = 60;

/// One RS256 public key from Clerk's JWKS endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClerkJwk {
    pub kid: String,
    pub n: Vec<u8>,
    pub e: Vec<u8>,
}

/// Verified claims extracted from a Clerk session JWT.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClerkClaims {
    pub sub: String,
    pub email: String,
    pub name: String,
    pub external_id: String,
}

/// Verifier holding Clerk's issuer, JWKS endpoint, and cached RSA keys.
pub struct ClerkVerifier {
    pub issuer: String,
    pub jwks_url: String,
    pub publishable_key: String,
    keys: Vec<ClerkJwk>,
    fetched_at: Option<Instant>,
}

impl Default for ClerkVerifier {
    fn default() -> Self {
        Self::from_env()
    }
}

impl ClerkVerifier {
    /// Configure Clerk JWKS verification from `CLERK_ISSUER`, `CLERK_JWKS_URL`, and
    /// `CLERK_PUBLISHABLE_KEY`, defaulting to the `sycnui` development instance.
    pub fn from_env() -> Self {
        let issuer = std::env::var("CLERK_ISSUER")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_CLERK_ISSUER.to_string());
        let jwks_url = std::env::var("CLERK_JWKS_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| format!("{issuer}/.well-known/jwks.json"));
        let publishable_key = std::env::var("CLERK_PUBLISHABLE_KEY")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_CLERK_PUBLISHABLE_KEY.to_string());
        Self { issuer, jwks_url, publishable_key, keys: Vec::new(), fetched_at: None }
    }

    /// Construct a verifier with preloaded JWKS keys (for deterministic offline tests).
    pub fn with_keys(issuer: &str, keys: Vec<ClerkJwk>) -> Self {
        Self {
            issuer: issuer.trim_end_matches('/').to_string(),
            jwks_url: String::new(),
            publishable_key: DEFAULT_CLERK_PUBLISHABLE_KEY.to_string(),
            keys,
            fetched_at: Some(Instant::now()),
        }
    }

    /// Whether `token` looks structurally like a compact 3-segment JWT.
    pub fn looks_like_jwt(token: &str) -> bool {
        token.starts_with("eyJ") && token.split('.').count() == 3
    }

    /// Parse Clerk's JWKS JSON payload into RS256 public keys.
    pub fn parse_jwks_json(body: &str) -> Result<Vec<ClerkJwk>, String> {
        let v: Value = serde_json::from_str(body).map_err(|e| format!("invalid jwks json: {e}"))?;
        let arr = v.get("keys").and_then(Value::as_array).ok_or_else(|| "jwks missing keys array".to_string())?;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut out = Vec::new();
        for item in arr {
            if item.get("kty").and_then(Value::as_str) != Some("RSA") {
                continue;
            }
            let kid = item.get("kid").and_then(Value::as_str).unwrap_or_default().to_string();
            let Some(n_str) = item.get("n").and_then(Value::as_str) else { continue };
            let Some(e_str) = item.get("e").and_then(Value::as_str) else { continue };
            let Ok(n) = b64.decode(n_str) else { continue };
            let Ok(e) = b64.decode(e_str) else { continue };
            if !kid.is_empty() && !n.is_empty() && !e.is_empty() {
                out.push(ClerkJwk { kid, n, e });
            }
        }
        Ok(out)
    }

    fn refresh_jwks(&mut self) -> Result<(), String> {
        if self.jwks_url.is_empty() {
            return Err("no JWKS URL configured".into());
        }
        let agent = ureq::Agent::new_with_config(
            ureq::config::Config::builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(8))).build(),
        );
        let resp = agent.get(&self.jwks_url).call().map_err(|e| format!("jwks fetch error: {e}"))?;
        let status = resp.status().as_u16();
        let body = resp.into_body().read_to_string().map_err(|_| "jwks read error".to_string())?;
        if status != 200 {
            return Err(format!("jwks returned HTTP {status}"));
        }
        let keys = Self::parse_jwks_json(&body)?;
        if keys.is_empty() {
            return Err("jwks returned zero usable RSA keys".into());
        }
        self.keys = keys;
        self.fetched_at = Some(Instant::now());
        Ok(())
    }

    fn find_key(&mut self, kid: &str) -> Result<ClerkJwk, String> {
        let stale = self.fetched_at.is_none_or(|t| t.elapsed() > JWKS_TTL);
        if (stale || !self.keys.iter().any(|k| k.kid == kid)) && !self.jwks_url.is_empty() {
            let _ = self.refresh_jwks();
        }
        self.keys.iter().find(|k| k.kid == kid).cloned().ok_or_else(|| "no matching Clerk signing key for token kid".to_string())
    }

    /// Verify a Clerk RS256 session JWT at the current timestamp.
    pub fn verify_jwt(&mut self, token: &str) -> Result<ClerkClaims, String> {
        let now_secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        self.verify_jwt_at(token, now_secs)
    }

    /// Verify a Clerk RS256 session JWT against `now_secs`.
    pub fn verify_jwt_at(&mut self, token: &str, now_secs: i64) -> Result<ClerkClaims, String> {
        let mut parts = token.split('.');
        let hdr_b64 = parts.next().ok_or("missing jwt header")?;
        let pay_b64 = parts.next().ok_or("missing jwt payload")?;
        let sig_b64 = parts.next().ok_or("missing jwt signature")?;
        if parts.next().is_some() {
            return Err("malformed jwt segment count".into());
        }

        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let hdr_raw = b64.decode(hdr_b64).map_err(|_| "invalid jwt header base64")?;
        let hdr: Value = serde_json::from_slice(&hdr_raw).map_err(|_| "invalid jwt header json")?;
        if hdr.get("alg").and_then(Value::as_str) != Some("RS256") {
            return Err("unsupported jwt alg (expected RS256)".into());
        }
        let kid = hdr.get("kid").and_then(Value::as_str).ok_or("jwt missing kid")?;

        let pay_raw = b64.decode(pay_b64).map_err(|_| "invalid jwt payload base64")?;
        let claims: Value = serde_json::from_slice(&pay_raw).map_err(|_| "invalid jwt payload json")?;

        let exp = claims.get("exp").and_then(Value::as_i64).ok_or("jwt missing exp")?;
        if now_secs > exp + CLOCK_SKEW_SECS {
            return Err("clerk token expired".into());
        }
        if let Some(nbf) = claims.get("nbf").and_then(Value::as_i64)
            && now_secs + CLOCK_SKEW_SECS < nbf
        {
            return Err("clerk token not valid yet".into());
        }
        let iss = claims.get("iss").and_then(Value::as_str).unwrap_or_default().trim_end_matches('/');
        if iss != self.issuer {
            return Err("clerk token issuer mismatch".into());
        }
        let sub = claims.get("sub").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("jwt missing sub")?.to_string();

        let jwk = self.find_key(kid)?;
        let sig = b64.decode(sig_b64).map_err(|_| "invalid jwt signature base64")?;
        let signing_input = format!("{hdr_b64}.{pay_b64}");
        RsaPublicKeyComponents { n: &jwk.n, e: &jwk.e }
            .verify(&RSA_PKCS1_2048_8192_SHA256, signing_input.as_bytes(), &sig)
            .map_err(|_| "clerk jwt signature verification failed".to_string())?;

        let email = claims.get("email").and_then(Value::as_str).unwrap_or_default().trim().to_lowercase();
        let name = claims.get("name").and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let external_id = claims.get("external_id").and_then(Value::as_str).unwrap_or_default().trim().to_string();

        Ok(ClerkClaims { sub, email, name, external_id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jwks_and_validates_jwt_structure_expiry_and_signature() {
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mod_b64 = b64.encode([0xABu8; 256]);
        let jwks_raw = format!(
            r#"{{
            "keys": [{{
                "use": "sig",
                "kty": "RSA",
                "kid": "test-kid",
                "alg": "RS256",
                "n": "{mod_b64}",
                "e": "AQAB"
            }}]
        }}"#
        );
        let keys = ClerkVerifier::parse_jwks_json(&jwks_raw).expect("parses RSA JWK");
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].kid, "test-kid");

        let mut verifier = ClerkVerifier::with_keys(DEFAULT_CLERK_ISSUER, keys);
        let hdr = b64.encode(br#"{"alg":"RS256","kid":"test-kid","typ":"JWT"}"#);

        let expired_pay = b64.encode(format!(r#"{{"sub":"user_1","iss":"{DEFAULT_CLERK_ISSUER}","exp":100}}"#).as_bytes());
        assert!(verifier.verify_jwt_at(&format!("{hdr}.{expired_pay}.AAAA"), 500).is_err());

        let wrong_iss_pay = b64.encode(br#"{"sub":"user_1","iss":"https://evil.example","exp":9999999999}"#);
        assert!(verifier.verify_jwt_at(&format!("{hdr}.{wrong_iss_pay}.AAAA"), 500).is_err());

        let valid_claims_bad_sig = b64.encode(format!(r#"{{"sub":"user_1","iss":"{DEFAULT_CLERK_ISSUER}","exp":9999999999}}"#).as_bytes());
        let err = verifier.verify_jwt_at(&format!("{hdr}.{valid_claims_bad_sig}.AAAA"), 500).expect_err("forged sig fails");
        assert!(err.contains("signature verification failed"), "{err}");
    }
}
