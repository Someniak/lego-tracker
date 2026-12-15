//! Excel export of the whole collection.
//!
//! One workbook, four sheets: Summary, Sets, Copies, Loose parts. Build
//! orchestration lives in `builder.rs`, workbook rendering in `render.rs`.
mod builder;
pub mod render;

pub use builder::{Export, build};
