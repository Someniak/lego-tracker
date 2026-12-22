//! Shared upper bounds for user-supplied numeric and configuration values.
//!
//! These caps keep every accepted value far away from the limits where
//! arithmetic in SQLite or Rust could overflow, while still leaving ample room
//! for a real collection. They are enforced in the services before persistence.
pub const MAX_COPY_QUANTITY: i64 = 10_000;
pub const MAX_PIECE_COUNT: i64 = 1_000_000;
pub const MAX_MINIFIG_COUNT: i64 = 100_000;
/// €1,000,000,000 in cents. A single box is never worth more than this.
pub const MAX_MONEY_CENTS: i64 = 100_000_000_000;
