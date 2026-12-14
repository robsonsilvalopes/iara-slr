//! Tipos e regras do AI LitReview.
//!
//! Este crate não faz IO: nada de rede, banco ou arquivos. É aqui que ficam as regras
//! que precisam dar o mesmo resultado que a versão web (seção 3.6 do plano).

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
