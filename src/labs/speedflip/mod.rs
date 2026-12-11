//! Speedflip Lab core (brief §8): the scripted ideal speedflip per kickoff
//! spawn and side, its timing search, and the per-attempt metrics.
//!
//! - [`metrics`]: pure metrics over a per-tick attempt ([`metrics::Frame`]).
//! - [`script`]: the parameterized speedflip input script and its RLCal form.
//! - [`sim`]: running scripts from a kickoff in RocketSim, and the search.
//! - [`ideal`]: the searched parameters per spawn and side.
//! - [`robust`]: time lost to human timing and stick error, and the
//!   parallel search that optimizes for it.
//! - [`compare`]: two kickoff recordings side by side (you against the
//!   ghost): per-phase differences, the gap on every tick, the verdict.
//! - [`recorded`]: attempts recorded in game (RLCal) as metric frames, and
//!   script parameters read off them to fit the ghost to the player.

pub mod compare;
pub mod ideal;
pub mod metrics;
pub mod recorded;
pub mod robust;
pub mod rlrec;
pub mod script;
pub mod sim;
