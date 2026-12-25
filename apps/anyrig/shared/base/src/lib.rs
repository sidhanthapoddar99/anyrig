//! What every part of anyrig needs from the computer it runs on: the home folder, files only the user
//! can read, locks, the clock, and this computer's own identity.

pub mod budget;
#[cfg(any(test, feature = "step-points"))]
pub mod child;
pub mod clock;
mod computer;
pub mod files;
pub mod home;
pub mod kept_proof;
pub mod lock;
pub mod manners;
pub mod node;
pub mod pace;
pub mod proof;
pub mod random;
pub mod steps;
pub mod stop;
pub mod together;
