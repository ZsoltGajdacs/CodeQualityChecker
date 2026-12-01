#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod facts;
mod graph;
mod scoring;
mod scoring_types;

pub use facts::*;
pub use graph::components;
pub use scoring::{ScoringCancelled, score, score_with_control};
pub use scoring_types::*;
