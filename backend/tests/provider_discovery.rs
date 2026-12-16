//! Provider discovery contract tests.
//!
//! Provider modules are discovered from `src/integrations/*/mod.rs` at build
//! time; nothing in application code names an integration. These tests prove
//! the discovery contract holds without hard-coding provider names: each folder
//! exposes exactly one public Provider and at most one keyed Provider, public
//! providers are always configured, keyed providers need credentials and sort
//! ahead of public fallbacks, and the registry views filter the discovered set
//! by capabilities and provider-supplied ids.
use std::sync::Arc;

use lego_tracker::integrations::{
    CatalogRegistry, PartRegistry, PriceRegistry, Provider, Registry, discover_providers,
    provider_folders,
};

fn ids(providers: &[Arc<dyn Provider>]) -> Vec<&'static str> {
    providers.iter().map(|provider| provider.id()).collect()
}

fn sorted_ids(mut providers: Vec<Arc<dyn Provider>>) -> Vec<&'static str> {
    providers.sort_by_key(|provider| provider.priority());
    ids(&providers)
}

#[test]
fn each_provider_folder_exposes_one_public_and_at_most_one_keyed_provider() {
    let folders = provider_folders();
    assert!(
        !folders.is_empty(),
        "build discovery found no provider folders"
    );

    for (folder, providers) in folders {
        let public: Vec<_> = providers
            .iter()
            .filter(|provider| !provider.requires_credentials())
            .collect();
        let keyed: Vec<_> = providers
            .iter()
            .filter(|provider| provider.requires_credentials())
            .collect();

        assert_eq!(
            public.len(),
            1,
            "{folder} must expose exactly one public Provider instance"
        );
        assert!(
            keyed.len() <= 1,
            "{folder} must expose at most one keyed Provider instance"
        );

        for provider in public {
            assert!(
                provider.configured(),
                "public provider {} must be configured without credentials",
                provider.id()
            );
            assert_eq!(
                provider.priority(),
                10,
                "public provider {} must use the default fallback priority",
                provider.id()
            );
        }
        for provider in keyed {
            assert_eq!(
                provider.priority(),
                0,
                "keyed provider {} must sort ahead of public fallbacks",
                provider.id()
            );
        }

        let mut names = ids(&providers);
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "duplicate provider id in {folder}");
    }
}

#[test]
fn discovery_matches_the_generated_folder_table_in_priority_order() {
    let expected: Vec<Arc<dyn Provider>> = provider_folders()
        .into_iter()
        .flat_map(|(_, providers)| providers)
        .collect();
    let discovered = discover_providers();

    assert_eq!(ids(&discovered), sorted_ids(expected));
    assert!(
        discovered
            .windows(2)
            .all(|pair| pair[0].priority() <= pair[1].priority()),
        "discovery must be ordered by provider priority"
    );

    let mut unique = ids(&discovered);
    unique.sort_unstable();
    let before = unique.len();
    unique.dedup();
    assert_eq!(before, unique.len(), "provider ids must be globally unique");
}

#[test]
fn public_providers_are_configured_and_every_core_capability_exists() {
    let providers = discover_providers();
    assert!(
        providers
            .iter()
            .filter(|provider| !provider.requires_credentials())
            .all(|provider| provider.configured()),
        "public providers must never require credentials"
    );
    assert!(providers.iter().any(|provider| provider.supports_catalog()));
    assert!(providers.iter().any(|provider| provider.supports_prices()));
    assert!(providers.iter().any(|provider| provider.supports_images()));
    assert!(providers.iter().any(|provider| provider.supports_parts()));
    assert!(
        providers
            .iter()
            .any(|provider| provider.supports_part_list())
    );
}

#[test]
fn registry_views_filter_the_discovered_set_by_capability_and_identity() {
    let providers = discover_providers();
    let registry = Registry::new(providers.clone());

    let configured_catalog_ids = |items: &[Arc<dyn Provider>]| -> Vec<&'static str> {
        items
            .iter()
            .filter(|provider| provider.configured() && provider.supports_catalog())
            .map(|provider| provider.id())
            .collect()
    };
    let configured_price_ids = |items: &[Arc<dyn Provider>]| -> Vec<&'static str> {
        items
            .iter()
            .filter(|provider| provider.configured() && provider.supports_prices())
            .map(|provider| provider.id())
            .collect()
    };
    let configured_part_ids = |items: &[Arc<dyn Provider>]| -> Vec<&'static str> {
        items
            .iter()
            .filter(|provider| provider.configured() && provider.supports_parts())
            .map(|provider| provider.id())
            .collect()
    };

    let mut sorted = providers;
    sorted.sort_by_key(|provider| provider.priority());
    assert_eq!(
        registry.catalog().configured_names(),
        configured_catalog_ids(&sorted)
    );
    assert_eq!(
        registry.prices().configured_names(),
        configured_price_ids(&sorted)
    );
    assert_eq!(
        registry.parts().configured_names(),
        configured_part_ids(&sorted)
    );
    let expected_part_list = sorted
        .iter()
        .find(|provider| provider.configured() && provider.supports_part_list())
        .map(|provider| provider.id());
    assert_eq!(
        registry
            .parts()
            .part_list_provider()
            .map(|provider| provider.id()),
        expected_part_list
    );
}

/// Minimal dynamic provider used to verify the registry does not depend on any
/// concrete integration identity.
struct StubProvider {
    id: &'static str,
    label: &'static str,
    priority: u8,
    configured: bool,
    keyed: bool,
    catalog: bool,
    prices: bool,
    parts: bool,
    part_list: bool,
    images: bool,
}

impl Provider for StubProvider {
    fn id(&self) -> &'static str {
        self.id
    }

    fn label(&self) -> &'static str {
        self.label
    }

    fn priority(&self) -> u8 {
        self.priority
    }

    fn configured(&self) -> bool {
        self.configured
    }

    fn requires_credentials(&self) -> bool {
        self.keyed
    }

    fn supports_catalog(&self) -> bool {
        self.catalog
    }

    fn supports_prices(&self) -> bool {
        self.prices
    }

    fn supports_parts(&self) -> bool {
        self.parts
    }

    fn supports_part_list(&self) -> bool {
        self.part_list
    }

    fn supports_images(&self) -> bool {
        self.images
    }
}

fn stub(id: &'static str, configured: bool, keyed: bool, capabilities: &[&str]) -> StubProvider {
    StubProvider {
        id,
        label: id,
        priority: if keyed { 0 } else { 10 },
        configured,
        keyed,
        catalog: capabilities.contains(&"catalog"),
        prices: capabilities.contains(&"prices"),
        parts: capabilities.contains(&"parts"),
        part_list: capabilities.contains(&"part_list"),
        images: capabilities.contains(&"images"),
    }
}

#[test]
fn registry_filters_by_credentials_and_capability_in_priority_order() {
    let providers: Vec<Arc<dyn Provider>> = vec![
        Arc::new(stub("public-catalog", true, false, &["catalog", "prices"])),
        Arc::new(stub("part-list", true, false, &["part_list"])),
        Arc::new(stub("keyed-parts", false, true, &["parts", "catalog"])),
    ];
    let without_keys = Registry::new(providers);
    assert_eq!(
        without_keys.catalog().configured_names(),
        vec!["public-catalog"]
    );
    assert_eq!(
        without_keys.prices().configured_names(),
        vec!["public-catalog"]
    );
    assert!(without_keys.parts().configured_names().is_empty());
    assert_eq!(
        without_keys
            .parts()
            .part_list_provider()
            .map(|provider| provider.id()),
        Some("part-list")
    );

    let providers: Vec<Arc<dyn Provider>> = vec![
        Arc::new(stub("public-catalog", true, false, &["catalog", "prices"])),
        Arc::new(stub("part-list", true, false, &["part_list"])),
        Arc::new(stub("keyed-parts", true, true, &["parts", "catalog"])),
    ];
    let with_keys = Registry::new(providers);
    assert_eq!(
        with_keys.catalog().configured_names(),
        vec!["keyed-parts", "public-catalog"]
    );
    assert_eq!(
        with_keys.prices().configured_names(),
        vec!["public-catalog"]
    );
    assert_eq!(with_keys.parts().configured_names(), vec!["keyed-parts"]);
    assert_eq!(
        with_keys
            .parts()
            .part_list_provider()
            .map(|provider| provider.id()),
        Some("part-list")
    );
}

#[test]
fn standalone_registries_share_the_same_filtering_contract() {
    let providers: Vec<Arc<dyn Provider>> = vec![
        Arc::new(stub("p2", true, false, &["prices"])),
        Arc::new(stub("p1", true, false, &["prices"])),
    ];
    let catalog = CatalogRegistry::new(providers.clone());
    assert!(catalog.configured_names().is_empty());
    let parts = PartRegistry::new(providers.clone());
    assert!(parts.configured_names().is_empty());
    let prices = PriceRegistry::new(providers);
    assert_eq!(prices.configured_names(), vec!["p2", "p1"]);
}
