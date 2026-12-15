//! Types and rules of IAra-slr.
//!
//! This crate does no IO: no network, database, or files. It holds the rules that must give the
//! same result as the web version (section 3.6 of the plan).

pub mod bibliography;
pub mod calibration;
pub mod exchange;
pub mod extraction;
pub mod framework;
pub mod llm;
pub mod php;
pub mod planning;
pub mod prisma;
pub mod project;
pub mod quality;
pub mod random;
pub mod screening;
pub mod steps;
pub mod studies;
pub mod templates;

pub use project::{ProjectInfo, ProjectInfoUpdate, ValidationError};
pub use steps::{steps_for, ReviewStep, StepGroup, StepStatus, REVIEW_STEPS};
