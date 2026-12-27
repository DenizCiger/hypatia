//! Numeric evaluation of worksheets.

mod builtins;
mod calculus;
mod complex;
mod error;
mod expr;
mod format;
mod kept;
mod labels;
mod locate;
mod matrix;
mod plot;
mod sheet;
mod symbolic;
mod symmatrix;
mod written;

pub use builtins::{function_names, is_builtin};
pub use complex::Cx;
pub use error::Error;
pub use expr::{Func, Nested, Value};
pub use format::{Formatted, Tail, format_complex, format_real, format_result};
pub use kept::{Budget, Kept, Key, Open, key};
pub use labels::{defined, labelled, labelled_part};
pub use locate::{Path, Place};
pub use matrix::Matrix;
pub use plot::{Limits, PlotOutcome, eval_plot};
pub use sheet::{Outcome, Waiting, evaluate, evaluate_kept, evaluate_with};
pub use symbolic::{Entry, Symbolic, literal};
