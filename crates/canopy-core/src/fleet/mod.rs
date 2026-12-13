//! The fleet: every repository below the root, what needs attention, and in what order.

mod attention;
mod scan;

pub use attention::{
    Attention, Concern, Level, attention, concern, concerns, fleet_order, last_activity,
    needs_attention,
};
pub use scan::{RepoKey, ScanStep, scan_step};
