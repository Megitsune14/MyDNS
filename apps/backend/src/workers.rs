//! Background tasks: query log recorder, device tracker, log retention and
//! hourly stats rollup.
//!
//! The DNS engine reaches this module only through a bounded queue. The
//! recorder empties it into a journal on disk, and copies the journal to the
//! database at the speed of the database.

mod journal;
mod maintenance;
mod queue;
mod recorder;

pub use journal::{Journal, Limits};
pub use maintenance::{Maintenance, roll_up};
pub use queue::QueryQueue;
pub use recorder::{Recorder, StoredHours};
