//! Price quote types and aggregation.
/// Which public page a figure came from. Serialised as a stable lowercase
/// string, because the SPA switches on it and never on the prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SourceId {
    #[serde(rename = "brickset")]
    Brickset,
    #[serde(rename = "brickowl")]
    BrickOwl,
    #[serde(rename = "bricklink")]
    BrickLink,
}

impl SourceId {
    /// The wire value. Spelled out rather than derived so a rename of the enum
    /// cannot silently change the API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Brickset => "brickset",
            Self::BrickOwl => "brickowl",
            Self::BrickLink => "bricklink",
        }
    }

    /// What to call it in the UI. Literal English: the app is English-only.
    pub fn label(self) -> &'static str {
        match self {
            Self::Brickset => "Brickset",
            Self::BrickOwl => "BrickOwl",
            Self::BrickLink => "BrickLink",
        }
    }
}

/// One source's own figure for one condition, kept so the mean can be shown
/// with its workings rather than as a number that appeared from nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceValue {
    pub source: SourceId,
    pub cents: i64,
}

/// A market quote for one set, aggregated across every source that answered.
///
/// `sealed_cents` and `opened_cents` are the **mean** of the figures discovered,
/// not one source's figure. `sealed_values` and `opened_values` are those
/// figures, so the UI can say "mean of Brickset €359.00 and BrickOwl €451.83"
/// instead of presenting an average as if it were a quote.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Quote {
    /// Mean of every sealed figure discovered. `None` when no source had one.
    pub sealed_cents: Option<i64>,
    /// Mean of every opened figure discovered.
    pub opened_cents: Option<i64>,
    /// The individual sealed figures behind `sealed_cents`, one per source.
    #[serde(default)]
    pub sealed_values: Vec<SourceValue>,
    /// The individual opened figures behind `opened_cents`.
    #[serde(default)]
    pub opened_values: Vec<SourceValue>,
    /// The launch price, when a source publishes one. Only Brickset does.
    pub intro_cents: Option<i64>,
    /// True when `intro_cents` is an aftermarket estimate rather than a shelf
    /// price — a retired set the source never sold.
    pub intro_is_estimate: bool,
    /// Live listings across every contributing source. `None` is "not stated",
    /// which is not the same as zero.
    pub listings: Option<i64>,
}

impl Quote {
    /// True when this quote carries at least one market figure. A source that
    /// answered with a page but no prices is not a successful quote.
    pub fn has_market(&self) -> bool {
        self.sealed_cents.is_some() || self.opened_cents.is_some()
    }

    /// Record one source's figures and re-derive the means.
    ///
    /// The means are computed here rather than read from a field because they are
    /// derived: a caller that pushed a value and forgot to recompute would leave a
    /// mean that disagrees with its own workings.
    pub fn add(&mut self, source: SourceId, sealed: Option<i64>, opened: Option<i64>) {
        if let Some(cents) = sealed {
            self.sealed_values.push(SourceValue { source, cents });
        }
        if let Some(cents) = opened {
            self.opened_values.push(SourceValue { source, cents });
        }
        self.recompute();
    }

    /// Merge another source's answer into this one.
    ///
    /// The introduction price is taken from the first source that has one and
    /// never overwritten: Brickset publishes the shelf price, and letting a later
    /// source replace it would turn a real RRP into whatever it guessed.
    pub fn absorb(&mut self, other: Quote) {
        self.sealed_values.extend(other.sealed_values);
        self.opened_values.extend(other.opened_values);
        if self.intro_cents.is_none() {
            self.intro_cents = other.intro_cents;
            self.intro_is_estimate = other.intro_is_estimate;
        }
        if let Some(count) = other.listings {
            self.listings = Some(self.listings.unwrap_or(0) + count);
        }
        self.recompute();
    }

    fn recompute(&mut self) {
        self.sealed_cents = mean_cents(&self.sealed_values);
        self.opened_cents = mean_cents(&self.opened_values);
    }

    /// Every source that contributed a figure, in the order they were asked.
    pub fn contributing_sources(&self) -> Vec<SourceId> {
        let mut out: Vec<SourceId> = Vec::new();
        for value in self.sealed_values.iter().chain(&self.opened_values) {
            if !out.contains(&value.source) {
                out.push(value.source);
            }
        }
        out
    }
}

/// The rounded mean of some figures, or `None` when there are none.
///
/// Rounded half-up to the cent, so the displayed mean never drifts from the
/// workings shown beside it by a cent of truncation.
pub fn mean_cents(values: &[SourceValue]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let total: i64 = values.iter().map(|v| v.cents).sum();
    let count = values.len() as i64;
    Some((total + count / 2) / count)
}

/// The `User-Agent` every outbound fetch uses.
///
/// A browser-ish UA is not deception: these sites serve 429 or a bot check to the
/// default library UA far more readily than to a browser one, and every fetch
/// here is one GET per thing, ever (the result is cached permanently). One
/// constant so the callers cannot drift apart.
pub const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/120.0 Safari/537.36";
