//! Tipos e regras do AI LitReview.
//!
//! Este crate não faz IO: nada de rede, banco ou arquivos. É aqui que ficam as regras
//! que precisam dar o mesmo resultado que a versão web (seção 3.6 do plano).

pub mod project;
pub mod steps;

pub use project::{ProjectInfo, ProjectInfoUpdate, ValidationError};
pub use steps::{steps_for, ReviewStep, StepGroup, REVIEW_STEPS};
