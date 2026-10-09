//! Template errors.

use crate::TemplateProblem;

/// A template that could not be found or instantiated.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// No template with that id is in the registry.
    #[error("template {id:?} is not in the live registry; available: {available}")]
    UnknownTemplate {
        /// The id that was asked for.
        id: String,
        /// Comma-separated list of ids that are present, so the caller can see the drift.
        available: String,
    },

    /// A proposed instantiation has problems. All of them are reported at once: fixing one
    /// keyword only to be told about the next wastes a deploy slot per round trip.
    #[error("cannot instantiate {id:?}: {}", render_problems(problems))]
    Instance {
        /// The template being instantiated.
        id: String,
        /// Every problem found, in declaration order then supplied order.
        problems: Vec<TemplateProblem>,
    },
}

fn render_problems(problems: &[TemplateProblem]) -> String {
    problems
        .iter()
        .map(|problem| format!("{}: {}", problem.keyword, problem.problem))
        .collect::<Vec<_>>()
        .join("; ")
}
