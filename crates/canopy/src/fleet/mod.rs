//! The fleet: finding repositories, keeping each one's reading current, and the fleet view.

mod detail;
mod present;
mod scan;
mod store;
mod view;
mod watch;

pub use store::Fleet;
pub use view::FleetView;
