//! OAuth 1.0a signing for the BrickLink Store API.
use std::collections::BTreeMap;

use base64::Engine as _;
use hmac::{Hmac, Mac};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use sha1::Sha1;

use super::client::BrickLink;

/// RFC 3986 unreserved characters are `A-Za-z0-9-._~`; everything else must be
/// percent-encoded when building the signature base string.
const ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

impl BrickLink {
    /// Build the `Authorization: OAuth ...` header for a signed request.
    ///
    /// The OAuth 1.0a signature base string is:
    ///
    /// ```text
    /// METHOD & percent_encode(scheme://host/path) & percent_encode(sorted params)
    /// ```
    ///
    /// where params are the `oauth_*` values plus any query/form parameters,
    /// sorted by encoded key then encoded value, and the signing key is
    /// `percent_encode(consumer_secret) & percent_encode(token_secret)`.
    pub fn authorization_header(
        &self,
        method: &str,
        url: &str,
        query: &BTreeMap<String, String>,
    ) -> String {
        let oauth = self.oauth_params(query);
        let signature = self.sign(method, url, &oauth);

        let mut header = String::from("OAuth ");
        let mut parts: Vec<String> = oauth
            .iter()
            // `realm` is not part of the signature and BrickLink does not want it.
            .map(|(k, v)| format!("{}=\"{}\"", enc(k), enc(v)))
            .collect();
        parts.push(format!("oauth_signature=\"{}\"", enc(&signature)));
        header.push_str(&parts.join(", "));
        header
    }

    /// The `oauth_*` parameters, minus the signature, including any query args.
    pub fn oauth_params(&self, query: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut params = BTreeMap::new();
        params.insert("oauth_consumer_key".into(), self.consumer_key.clone());
        params.insert("oauth_token".into(), self.token_value.clone());
        params.insert("oauth_nonce".into(), nonce());
        // Seconds since the epoch. BrickLink rejects a clock skew beyond a few
        // minutes, so this must be real time, not a counter.
        params.insert(
            "oauth_timestamp".into(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
                .to_string(),
        );
        // HMAC-SHA1 is the only signature method BrickLink documents.
        params.insert("oauth_signature_method".into(), "HMAC-SHA1".into());
        params.insert("oauth_version".into(), "1.0".into());
        for (k, v) in query {
            params.insert(k.clone(), v.clone());
        }
        params
    }

    pub fn sign(&self, method: &str, url: &str, params: &BTreeMap<String, String>) -> String {
        // Query parameters travel in the URL for BrickLink's Store API; they are
        // already folded into `params`, so the base string uses the bare URL.
        let base_url = url.split('?').next().unwrap_or(url);
        let normalized = params
            .iter()
            .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
            .collect::<Vec<_>>()
            .join("&");

        let base = format!("{}&{}&{}", method, enc(base_url), enc(&normalized));
        let key = format!("{}&{}", enc(&self.consumer_secret), enc(&self.token_secret));

        let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(key.as_bytes())
            .expect("HMAC accepts a key of any length");
        mac.update(base.as_bytes());
        base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes())
    }
}

/// Percent-encode per RFC 3986 / OAuth.
pub fn enc(value: &str) -> String {
    utf8_percent_encode(value, ENCODE_SET).to_string()
}

pub fn nonce() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}
