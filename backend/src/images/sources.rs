//! Image source URLs and key normalisation.
//!
//! Provider-specific image URLs and key rules are supplied by each provider
//! through the generic [`Provider`] interface; this module only orchestrates
//! candidate discovery, canonical cache keys and optional host rewriting.
use std::sync::Arc;

use crate::integrations::model::ImageKind;
use crate::integrations::{Provider, discover_providers};

/// What an image key refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Set,
    Part,
}

impl Kind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Kind::Set => "set",
            Kind::Part => "part",
        }
    }
}

impl From<Kind> for ImageKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Set => ImageKind::Set,
            Kind::Part => ImageKind::Part,
        }
    }
}

/// Where images are read from.
///
/// `providers` is the discovered provider set; each image-capable provider
/// contributes its own URLs. `hosts` rewrites every candidate onto an override
/// host for local development and fake-upstream tests.
#[derive(Clone)]
pub struct Sources {
    hosts: Vec<String>,
    providers: Arc<Vec<Arc<dyn Provider>>>,
}

impl Sources {
    /// The real CDNs.
    pub fn live() -> Self {
        Self {
            hosts: Vec::new(),
            providers: Arc::new(discover_providers()),
        }
    }

    /// The providers from an existing registry, so a caller can share the same
    /// discovered set.
    pub fn from_providers(providers: Arc<Vec<Arc<dyn Provider>>>) -> Self {
        Self {
            hosts: Vec::new(),
            providers,
        }
    }

    /// A single host, for tests. Every candidate URL keeps its path and gets
    /// this host instead.
    pub fn fixed(base_url: impl Into<String>) -> Self {
        Self {
            hosts: vec![base_url.into().trim_end_matches('/').to_string()],
            providers: Arc::new(discover_providers()),
        }
    }

    /// `IMAGE_BASE_URL` when set (local development against saved files),
    /// otherwise the live CDNs.
    pub fn from_env() -> Self {
        Self::from_env_with(Arc::new(discover_providers()))
    }

    /// Same as [`from_env`](Self::from_env), but shares an already-discovered
    /// provider set (e.g. the application registry's).
    pub fn from_env_with(providers: Arc<Vec<Arc<dyn Provider>>>) -> Self {
        match std::env::var(BASE_URL_ENV) {
            Ok(v) if !v.trim().is_empty() => Self {
                hosts: vec![v.trim_end_matches('/').to_string()],
                providers,
            },
            _ => Self {
                hosts: Vec::new(),
                providers,
            },
        }
    }

    /// Canonical cache key for a raw route key, discovered from the providers
    /// that own each key namespace.
    pub fn canonical_key(&self, kind: Kind, key: &str) -> Option<String> {
        canonical_key(&self.providers, kind, key)
    }

    /// Candidate URLs for a canonical key, in provider order, rewritten onto
    /// the override host if one is configured.
    pub fn urls_for(&self, kind: Kind, canonical_key: &str) -> Vec<String> {
        let image_kind = ImageKind::from(kind);
        let mut urls = Vec::new();
        for provider in self.providers.iter() {
            if provider.supports_images() {
                urls.extend(provider.image_urls(image_kind, canonical_key));
            }
        }

        if self.hosts.is_empty() {
            return urls;
        }
        let host = &self.hosts[0];
        urls.into_iter()
            .map(|url| {
                let path = url
                    .split_once("://")
                    .map(|(_, rest)| rest)
                    .and_then(|rest| rest.split_once('/'))
                    .map(|(_, path)| path)
                    .unwrap_or("");
                format!("{host}/{path}")
            })
            .collect()
    }

    /// Validate/normalise a raw key and return all candidate URLs.
    pub fn urls(&self, kind: Kind, key: &str) -> Vec<String> {
        let Some(normalized) = self.canonical_key(kind, key) else {
            return Vec::new();
        };
        self.urls_for(kind, &normalized)
    }
}

/// Overrides every CDN host when set, so local development can point at saved
/// files instead of the network.
const BASE_URL_ENV: &str = "IMAGE_BASE_URL";

/// Validate a part number before it reaches a URL path (LDraw image namespace).
pub use crate::integrations::rebrickable::public::normalize_image_part_number as normalize_part_number;

fn canonical_key(providers: &[Arc<dyn Provider>], kind: Kind, key: &str) -> Option<String> {
    let image_kind = ImageKind::from(kind);
    providers
        .iter()
        .filter(|provider| provider.supports_images())
        .find_map(|provider| provider.canonical_image_key(image_kind, key))
}

/// Validate and canonicalise a raw image route key using discovered providers.
pub fn normalize_image_key(kind: Kind, key: &str) -> Option<String> {
    let providers = discover_providers();
    canonical_key(&providers, kind, key)
}

/// Build the cache key for an image from its canonical key.
pub fn image_key_for(kind: Kind, canonical: &str) -> String {
    format!("{}:{canonical}", kind.as_str())
}

/// Canonicalise and build the cache key for a raw image request.
pub fn image_key(kind: Kind, key: &str) -> String {
    let normalized = normalize_image_key(kind, key)
        .unwrap_or_else(|| key.trim().to_ascii_lowercase().replace("grey", "gray"));
    image_key_for(kind, &normalized)
}
