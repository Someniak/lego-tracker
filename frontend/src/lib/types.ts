/** Wire types: the exact shape the Rust API returns.
 *
 * These mirror `backend/src/models.rs`. When a field changes there it changes
 * here in the same commit — there is no code generation, so this file IS the
 * contract. Money is always integer cents; never a float.
 */

export type User = {
  id: number;
  email: string;
  name: string;
};

export type ChangePasswordIn = {
  current_password: string;
  new_password: string;
};

export type Condition = "sealed" | "complete" | "built" | "incomplete";

/** One condition bucket on a kit card, with how many live sets it covers. */
export type ConditionCount = {
  condition: string;
  copies: number;
};

export const CONDITIONS: Condition[] = ["sealed", "complete", "built", "incomplete"];

/** A catalog entry: what a set IS. */
export type Kit = {
  id: number;
  set_number: string;
  name: string;
  theme: string;
  release_year: number | null;
  piece_count: number;
  minifig_count: number;
  retail_price_cents: number;
  notes: string;
  created_at: string;
  updated_at: string;
  /** Live copies you own of this set. */
  owned_count: number;
  /** owned_count × piece_count — what this set contributes to the piece total. */
  owned_pieces: number;
  /** Live worth of the owned copies (appraised, else latest market, else retail). */
  owned_value_cents: number;
  /** What the owned copies cost to acquire (RRP fallback where unrecorded). */
  spent_cents: number;
  /** True when a live copy has a known paid amount (recorded or RRP fallback). */
  paid_known: boolean;
  /** Preferred condition for single-tag consumers such as the export, or "" when none. */
  condition: string;
  /** Every condition you own this set in, with its own count. */
  conditions: ConditionCount[];
  /** Newest collected market estimate for a sealed copy, when known. */
  market_new_cents: number | null;
  /** Newest collected market estimate for an opened copy, when known. */
  market_used_cents: number | null;
  /** When the market snapshot was collected. */
  market_fetched_at: string | null;
  /** True when that market snapshot is older than the stale window. */
  market_is_stale: boolean;
};

/** One physical box, with the kit context needed to render it on its own. */
export type Copy = {
  id: number;
  kit_id: number;
  condition: Condition;
  quantity: number;
  purchase_price_cents: number;
  /** True when purchase_price_cents was explicitly entered (0 is valid). */
  purchase_price_recorded: boolean;
  /** True when received as a gift: retail price is the cost basis for gain. */
  is_gift: boolean;
  purchase_date: string | null;
  value_cents: number | null;
  storage_location: string;
  notes: string;
  sold_at: string | null;
  sold_price_cents: number | null;
  created_at: string;
  updated_at: string;
  kit_name: string;
  set_number: string;
  /** quantity × effective_value_cents; null when no value is known. */
  total_value_cents: number | null;
  /** Manual appraisal, else latest collected market estimate for the condition, else retail. */
  effective_value_cents: number | null;
  /** Recorded purchase price, else the set's RRP when unrecorded. */
  effective_paid_cents: number | null;
  /** Where effective_paid_cents came from. */
  paid_source: "recorded" | "retail" | "gift" | "none";
  /** Where effective_value_cents came from. */
  value_source: "manual" | "market" | "retail" | "none";
  /** When the market snapshot behind a "market" value was collected. */
  value_fetched_at: string | null;
  /** True when that market snapshot is older than the stale window. */
  value_is_stale: boolean;
  is_sold: boolean;
};

export type ThemeStat = {
  theme: string;
  kits: number;
  pieces: number;
  value_cents: number;
};

export type ConditionStat = {
  condition: string;
  copies: number;
  value_cents: number;
  spent_cents: number;
  spent_known: boolean;
};

/** Everything the dashboard renders, in one response. */
export type Stats = {
  kits: number;
  copies: number;
  kit_pieces: number;
  total_pieces: number;
  kits_value_cents: number;
  total_value_cents: number;
  total_spent_cents: number;
  total_spent_known: boolean;
  sold_count: number;
  sold_value_cents: number;
  themes: ThemeStat[];
  by_condition: ConditionStat[];
};

export type KitInput = {
  set_number: string;
  name: string;
  theme: string;
  release_year: number | null;
  piece_count: number;
  minifig_count: number;
  retail_price_cents: number;
  notes: string;
};

export type CopyInput = {
  condition: Condition;
  quantity: number;
  /** `null` means unrecorded (fall back to RRP); `0` is an explicit free copy. */
  purchase_price_cents: number | null;
  /** Gift copies ignore purchase_price_cents and use the set's retail price. */
  is_gift: boolean;
  purchase_date: string | null;
  value_cents: number | null;
  storage_location: string;
  notes: string;
};

// ------------------------------------------------------------------ catalog

/** The keyless catalog needs no configuration; the counts let the UI show the
 * cache growing. */
export type CatalogStatus = {
  configured: boolean;
  source: string;
  cached_sets: number;
  cached_images: number;
  cached_image_bytes: number;
};

export type RefreshExistingFailure = {
  kit_id: number;
  set_number: string;
  name: string;
  code: string;
  message: string;
};

export type RefreshExistingReport = {
  total: number;
  updated: number;
  unchanged: number;
  failed: RefreshExistingFailure[];
};

/** A set as the catalog knows it, shaped to prefill the kit form. */
export type CatalogSet = {
  /** Fields matching KitInput — assign straight into the form. */
  kit: KitInput;
  suggested_theme: string;
  piece_count: number;
  minifig_count: number;
  /** True when the answer came from the permanent cache, not the network. */
  from_cache: boolean;
  /** The catalog's launch RRP, offered as a suggestion. Never written over
   * your own price. */
  suggested_retail_cents: number | null;
  /** Current market value. A hint, not an appraisal. */
  market_value_new_cents: number | null;
  market_value_used_cents: number | null;
  /** True when the "RRP" is an aftermarket estimate, not a shelf price. */
  retail_is_estimate: boolean;
  image_url: string | null;
  /** When the catalog was last read, for "as of <date>". */
  fetched_at: string;
};

// ------------------------------------------------------------------ pricing

/** Where a row's introduction price came from. */
export type IntroSource = "catalog" | "recorded" | "none";

/**
 * A provider-supplied market source id. Dynamic: the backend discovers
 * providers and sends each provider's own `id()`, so no fixed union is kept.
 */
export type MarketSource = string;

/** One source's own figure for one condition, so a mean can show its workings. */
export type SourceValue = {
  source: MarketSource;
  /** Display label supplied by the provider; old cached payloads may omit it. */
  label?: string;
  cents: number;
};

/** One set costed at today's market price. */
export type PriceRow = {
  kit_id: number;
  set_number: string;
  name: string;
  theme: string;
  /** Live boxes you own, summed over quantities. 0 means the set is a wish-list row. */
  owned_count: number;
  /** LEGO's launch price in cents, when known. */
  intro_cents: number | null;
  /** `catalog` (the RRP), `recorded` (your kit's retail price) or `none`. */
  intro_source: IntroSource;
  /** True when the "RRP" is an aftermarket estimate, not a shelf price. */
  intro_is_estimate: boolean;
  /** What a sealed box fetches today: the mean of every sealed figure found. */
  unopened_cents: number | null;
  /** What an opened, complete copy fetches today: the mean of every figure found. */
  opened_cents: number | null;
  /** The individual sealed figures behind `unopened_cents`, one per source. */
  sealed_sources: SourceValue[];
  /** The individual opened figures behind `opened_cents`. */
  opened_sources: SourceValue[];
  /** Every source that contributed a figure, in chain order. Empty if none. */
  market_sources: MarketSource[];
  /**
   * How many live listings the figure was drawn from, when any source says.
   * `null` is "not stated", which is not the same as zero.
   */
  market_listings: number | null;
  /** When the market figures were read; null means never looked up. */
  fetched_at: string | null;
  /** True when the quote is older than the server's stale window. */
  is_stale: boolean;
  /** False when this set has no cached catalog page at all. */
  has_price: boolean;
  /** Sources that refused during an explicit refresh of this set. */
  refused_sources: RefusedSource[];
};

/** What the collection would fetch at today's prices, in cents. */
export type PriceTotals = {
  copies: number;
  /**
   * The same boxes split by condition. Every box is exactly one of these, so
   * they sum to `copies` — which is why the sealed total and the opened total
   * each cover only their own boxes instead of both counting every box.
   */
  sealed_boxes: number;
  opened_boxes: number;
  /**
   * How many of those boxes the corresponding figure actually covers. A sealed
   * box whose set has no sealed price is not in `unopened_cents`, so the cards
   * print these instead of the raw counts.
   */
  sealed_boxes_priced: number;
  opened_boxes_priced: number;
  sets: number;
  sets_priced: number;
  intro_cents: number;
  /** Each sealed mean × the sealed boxes owned. */
  unopened_cents: number;
  /** Each opened mean × the opened boxes owned. */
  opened_cents: number;
  /** Sealed + opened: the whole collection sold both ways. */
  combined_cents: number;
  /** The same boxes valued at introduction, once — not counted both ways. */
  combined_intro_cents: number;
  /** Sets carrying both an introduction and a market price. */
  compared_sets: number;
  /** Signed: a set that lost value is negative. */
  unopened_gain_cents: number;
  opened_gain_cents: number;
  /** Signed whole percentages; `null` when there is nothing to divide by. */
  unopened_gain_pct: number | null;
  opened_gain_pct: number | null;
  combined_gain_cents: number;
  combined_gain_pct: number | null;
  /** Which sources priced each condition, and over how many sets. */
  sealed_sources: TotalSource[];
  opened_sources: TotalSource[];
};

/** One source's share of a condition's total: which source, over how many sets. */
export type TotalSource = {
  id: MarketSource;
  label: string;
  sets: number;
};

/** One entry in the source chain the rescan asks, in order. */
export type SourceInfo = {
  id: MarketSource;
  label: string;
  /** True for the source that priced the most rows, so the UI can lead with it. */
  primary: boolean;
  /** How many sets this source contributed a figure for. */
  priced_sets: number;
};

/** The whole pricing screen, in one response. */
export type PriceList = {
  rows: PriceRow[];
  source: string;
  /** Every source the rescan asks, in the order it asks them. */
  sources: SourceInfo[];
  stale_after_days: number;
  totals: PriceTotals;
};

/** A source that refused requests during a rescan, and for how many sets. */
export type RefusedSource = {
  id: string;
  label: string;
  sets: number;
};

/** One price source's live activity during a full scan. */
export type SourceProgress = {
  id: string;
  label: string;
  active: number;
  queried: number;
};

/** One set currently being queried during a full scan. */
export type ActiveSetProgress = {
  set_number: string;
  name: string;
};

/** One historical price snapshot kept for a set. */
export type PriceHistoryPoint = {
  fetched_at: string;
  intro_cents: number | null;
  unopened_cents: number | null;
  opened_cents: number | null;
  sealed_sources: SourceValue[];
  opened_sources: SourceValue[];
  market_sources: string[];
  market_listings: number | null;
  is_stale: boolean;
};

/** A set's retained price history, newest first, for its individual page. */
export type KitPriceHistory = {
  kit_id: number;
  set_number: string;
  history: PriceHistoryPoint[];
};

/** Live progress for the owner's full price scan. */
export type RescanStatus = {
  running: boolean;
  total: number;
  completed: number;
  refreshed: number;
  unpriced: number;
  failed: number;
  current_set: string | null;
  active_sets: ActiveSetProgress[];
  sources: SourceProgress[];
};

/** What a full rescan did. */
export type RescanReport = {
  /** Sets that now carry a market figure — at least one source answered. */
  refreshed: number;
  /** Sets read without error where no source had a price. */
  unpriced: number;
  failed: { set_number: string; code: string; message: string }[];
  /** Every listed set, whether or not it needed a request. */
  total: number;
  /** Sources that refused at least one request, so a thin mean is explained. */
  refused: RefusedSource[];
};

// ----------------------------------------------------------------- settings

/** Where a saved credential came from; the value itself is never returned. */
export type SecretStatus = {
  configured: boolean;
  source: "app" | "environment" | "none";
  /** Number of keys in a pooled credential (Brickset), when applicable. */
  count?: number;
};

/** The write-only settings view returned by GET/PUT /api/settings. */
export type Settings = {
  brickset_api_keys: SecretStatus;
  brickset_public_prices: boolean;
  brickset_public_gap_ms: number;
  rebrickable_api_key: SecretStatus;
  brickowl_api_key: SecretStatus;
  brickowl_country: string;
  bricklink_consumer_key: SecretStatus;
  bricklink_consumer_secret: SecretStatus;
  bricklink_token_value: SecretStatus;
  bricklink_token_secret: SecretStatus;
  /** Optional endpoint overrides; `null` means the provider default. */
  brickset_api_base_url: string | null;
  brickset_public_base_url: string | null;
  rebrickable_api_base_url: string | null;
  brickowl_api_base_url: string | null;
  brickowl_public_base_url: string | null;
  brickowl_fx_url: string | null;
  bricklink_api_base_url: string | null;
  image_base_url: string | null;
};

/** Partial update. Omitted fields stay unchanged; an empty secret clears the
 * app override and falls back to the environment. */
export type SettingsUpdate = {
  brickset_api_keys?: string;
  brickset_public_prices?: boolean;
  brickset_public_gap_ms?: number;
  rebrickable_api_key?: string;
  brickowl_api_key?: string;
  brickowl_country?: string;
  bricklink_consumer_key?: string;
  bricklink_consumer_secret?: string;
  bricklink_token_value?: string;
  bricklink_token_secret?: string;
  brickset_api_base_url?: string;
  brickset_public_base_url?: string;
  rebrickable_api_base_url?: string;
  brickowl_api_base_url?: string;
  brickowl_public_base_url?: string;
  brickowl_fx_url?: string;
  bricklink_api_base_url?: string;
  image_base_url?: string;
};
