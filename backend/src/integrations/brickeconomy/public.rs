//! BrickEconomy has no keyless provider: the API needs an `x-apikey` header.
use crate::integrations::traits::Provider;

#[derive(Clone, Copy, Default)]
pub struct BrickEconomyPublic;

impl Provider for BrickEconomyPublic {
    fn id(&self) -> &'static str {
        "brickeconomy"
    }

    fn label(&self) -> &'static str {
        "BrickEconomy"
    }
}
