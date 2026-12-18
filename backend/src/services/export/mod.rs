//! Excel export of the whole collection.
//!
//! One workbook, three sheets: Summary, Sets, Copies. Build
//! orchestration lives in `builder.rs`, workbook rendering in `render.rs`.
mod builder;
pub mod render;

pub use builder::{Export, build};
