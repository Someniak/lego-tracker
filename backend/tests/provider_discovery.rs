//! Provider discovery contract tests.
//!
//! These prove the structural invariants the registry relies on: each provider
//! folder exposes at most one public Provider and at most one keyed Provider,
//! public providers are always configured, keyed providers need credentials and
//! sort ahead of public fallbacks, and capability-filtered views are assembled
//! from discovery rather than hard-coded provider names.
use std::sync::Arc;

use lego_tracker::integrations::brickset::providers as brickset_providers;
use lego_tracker::integrations::rebrickable::providers as rebrickable_providers;
use lego_tracker::integrations::{
    BricksetApi, BricksetPublic, Provider, Rebrickable, RebrickablePublic, Registry, bricklink,
    brickowl, discover_providers,
};

fn ids(providers: &[Arc<dyn Provider>]) -> Vec<&'static str> {
    providers.iter().map(|provider| provider.id()).collect()
}

fn ids_where(
    providers: &[Arc<dyn Provider>],
    capability: impl Fn(&Arc<dyn Provider>) -> bool,
) -> Vec<&'static str> {
    providers
        .iter()
        .filter(|provider| capability(provider))
        .map(|provider| provider.id())
        .collect()
}

#[test]
fn each_provider_folder_exposes_at_most_one_public_and_one_keyed_provider() {
    struct FolderContract {
        name: &'static str,
        providers: Vec<Arc<dyn Provider>>,
        public: usize,
        keyed: usize,
    }

    let folders = vec![
        FolderContract {
            name: "brickset",
            providers: brickset_providers(),
            public: 1,
            keyed: 1,
        },
        FolderContract {
            name: "rebrickable",
            providers: rebrickable_providers(),
            public: 1,
            keyed: 1,
        },
        FolderContract {
            name: "brickowl",
            providers: brickowl::providers(),
            public: 1,
            keyed: 0,
        },
        FolderContract {
            name: "bricklink",
            providers: bricklink::providers(),
            public: 1,
            keyed: 0,
        },
    ];

    for FolderContract {
        name,
        providers,
        public: expected_public,
        keyed: expected_keyed,
    } in folders
    {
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
            expected_public,
            "{name} must expose exactly one public Provider instance"
        );
        assert_eq!(
            keyed.len(),
            expected_keyed,
            "{name} must expose at most one keyed Provider instance"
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
        assert_eq!(before, names.len(), "duplicate provider id in {name}");
    }
}

#[test]
fn discovery_orders_keyed_before_public_and_exposes_expected_capabilities() {
    let providers = discover_providers();

    assert_eq!(
        ids(&providers),
        vec![
            "brickset-api",
            "rebrickable-api",
            "brickset-public",
            "rebrickable-public",
            "brickowl",
            "bricklink",
        ]
    );
    assert!(
        providers
            .windows(2)
            .all(|pair| pair[0].priority() <= pair[1].priority()),
        "discovery must be ordered by provider priority"
    );

    assert_eq!(
        ids_where(&providers, |provider| provider.supports_catalog()),
        vec!["brickset-api", "rebrickable-api", "brickset-public"]
    );
    assert_eq!(
        ids_where(&providers, |provider| provider.supports_prices()),
        vec!["brickset-public", "brickowl", "bricklink"]
    );
    assert_eq!(
        ids_where(&providers, |provider| provider.supports_images()),
        vec!["brickset-public", "rebrickable-public", "bricklink"]
    );
    assert_eq!(
        ids_where(&providers, |provider| provider.supports_parts()),
        vec!["rebrickable-api"]
    );
    assert_eq!(
        ids_where(&providers, |provider| provider.supports_part_list()),
        vec!["rebrickable-public"]
    );
}

#[test]
fn public_providers_are_always_configured_and_keyed_need_credentials() {
    let providers = discover_providers();
    for provider in providers
        .iter()
        .filter(|provider| !provider.requires_credentials())
    {
        assert!(
            provider.configured(),
            "public provider {} must not require keys",
            provider.id()
        );
    }

    let unconfigured_keyed: Vec<Arc<dyn Provider>> = vec![
        Arc::new(BricksetApi::new("", "http://127.0.0.1:1").with_gap(0)),
        Arc::new(Rebrickable::new("", "http://127.0.0.1:1").with_gap(0)),
    ];
    for provider in unconfigured_keyed {
        assert!(provider.requires_credentials());
        assert!(
            !provider.configured(),
            "keyed provider {} must be unconfigured without its key",
            provider.id()
        );
        assert_eq!(provider.priority(), 0);
    }
}

#[test]
fn registry_filters_by_credentials_and_capability_in_priority_order() {
    let without_keys = Registry::new(vec![
        Arc::new(BricksetPublic::new("http://127.0.0.1:1")),
        Arc::new(RebrickablePublic::new("http://127.0.0.1:1")),
        Arc::new(BricksetApi::new("", "http://127.0.0.1:1")),
        Arc::new(Rebrickable::new("", "http://127.0.0.1:1")),
    ]);
    assert_eq!(
        without_keys.catalog().configured_names(),
        vec!["brickset-public"]
    );
    assert_eq!(
        without_keys.prices().configured_names(),
        vec!["brickset-public"]
    );
    assert!(without_keys.parts().configured_names().is_empty());
    assert_eq!(
        without_keys
            .parts()
            .part_list_provider()
            .map(|provider| provider.id()),
        Some("rebrickable-public")
    );

    let with_keys = Registry::new(vec![
        Arc::new(BricksetPublic::new("http://127.0.0.1:1")),
        Arc::new(RebrickablePublic::new("http://127.0.0.1:1")),
        Arc::new(BricksetApi::new("test-key", "http://127.0.0.1:1")),
        Arc::new(Rebrickable::new("test-key", "http://127.0.0.1:1")),
    ]);
    assert_eq!(
        with_keys.catalog().configured_names(),
        vec!["brickset-api", "rebrickable-api", "brickset-public"]
    );
    assert_eq!(
        with_keys.parts().configured_names(),
        vec!["rebrickable-api"]
    );
    assert_eq!(
        with_keys
            .parts()
            .part_list_provider()
            .map(|provider| provider.id()),
        Some("rebrickable-public")
    );
}
