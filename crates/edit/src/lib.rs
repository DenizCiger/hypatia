//! Editing one math region: an expression, a cursor, and commands. No keyboard, no drawing.

mod command;
mod cursor;
mod editor;
mod result;
mod row;
mod text;
mod tree;

pub use command::{Cells, Command};
pub use cursor::{At, Cursor, covered, stops, stops_at, valid};
pub use editor::{Editor, name_char};
pub use result::{Results, with_results};
pub use text::{PARAGRAPH, TextEditor, indents};
pub use tree::{Path, get, is_big};
