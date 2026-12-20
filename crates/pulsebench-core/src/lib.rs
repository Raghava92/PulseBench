//! PulseBench core: the contract every contender implements a UI shell over.
//!
//! Nothing here depends on a UI toolkit. A contender owns only presentation;
//! the data model, the deterministic fixture, storage, search and digests are
//! shared so that results are comparable and no framework is favoured.

pub mod app;
pub mod benchmark_clock;
pub mod date;
pub mod digest;
pub mod fixture;
pub mod gallery;
pub mod identity;
pub mod markdown;
pub mod markers;
pub mod model;
pub mod phase;
pub mod rng;
pub mod search;
pub mod shortcut;
pub mod store;
pub mod table;

pub use app::{Effect, Page, TaskFilter, Workbench};
pub use shortcut::{action_for, Action};
pub use fixture::{Fixture, Profile};
pub use model::{DataRow, Note, NoteHead, Priority, Status, Task};
pub use store::{Store, StoreError};
