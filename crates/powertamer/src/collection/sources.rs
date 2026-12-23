//! Native readers behind the collection layer (ADR 0013, ADR 0037 §1). Each reader parses
//! Windows records from bytes, so the parsers test on every platform; only the calls that fill
//! those bytes are Windows-only.

mod bytes;
pub mod memory;
pub mod topology;
