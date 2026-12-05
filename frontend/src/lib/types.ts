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

export type Condition = "sealed" | "complete" | "built" | "incomplete";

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
  /** Live worth of the owned copies (appraised value, else retail). */
  owned_value_cents: number;
  /** What the owned copies cost to acquire. */
  spent_cents: number;
  /** The condition to show on the card, or "" when you own none. */
  condition: string;
};

/** One physical box, with the kit context needed to render it on its own. */
export type Copy = {
  id: number;
  kit_id: number;
  condition: Condition;
  quantity: number;
  purchase_price_cents: number;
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
  /** quantity × effective_value_cents. */
  total_value_cents: number;
  /** The per-copy value used for totals (appraised, else retail). */
  effective_value_cents: number;
  is_sold: boolean;
};

/** A row of bulk loose pieces. */
export type Part = {
  id: number;
  part_number: string;
  name: string;
  color: string;
  category: string;
  quantity: number;
  unit_value_cents: number;
  storage_location: string;
  notes: string;
  created_at: string;
  updated_at: string;
  total_value_cents: number;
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
};

/** Everything the dashboard renders, in one response. */
export type Stats = {
  kits: number;
  copies: number;
  parts_rows: number;
  kit_pieces: number;
  part_pieces: number;
  total_pieces: number;
  kits_value_cents: number;
  parts_value_cents: number;
  total_value_cents: number;
  total_spent_cents: number;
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
  purchase_price_cents: number;
  purchase_date: string | null;
  value_cents: number | null;
  storage_location: string;
  notes: string;
};

export type PartInput = {
  part_number: string;
  name: string;
  color: string;
  category: string;
  quantity: number;
  unit_value_cents: number;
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

/** A set as the catalog knows it, shaped to prefill the kit form. */
export type CatalogSet = {
  /** Fields matching KitInput — assign straight into the form. */
  kit: KitInput;
  suggested_theme: string;
  piece_count: number;
  minifig_count: number;
  distinct_parts: number;
  category_name: string;
  /** Always empty for the keyless source: a set page carries no parts list. */
  parts: CatalogPart[];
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

/** One line of a set's contents. Retained for the optional BrickLink source. */
export type CatalogPart = {
  part_number: string;
  name: string;
  color: string;
  quantity: number;
  kind: string;
};

/** A part number resolved to its name, from the keyless parts list. */
export type PartLookup = {
  part_number: string;
  name: string;
  material: string;
  /** False when the catalog has no such number. */
  found: boolean;
  /** True when the answer came from the local cache rather than the network. */
  from_cache: boolean;
};
