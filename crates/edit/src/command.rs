use hypatia_model::{Expr, Op};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// A typed character, with Mathcad's meaning of `+ - * / ^ ( ) , : = < > ! \ | " %`.
    Char(char),
    /// An operator between two operands.
    Infix(Op),
    /// Strg+Umschalt+D, Strg+D, Strg+Umschalt+I, Strg+Umschalt+4 and +3: an empty derivative,
    /// partial derivative, integral, sum or product.
    Template(Op),
    /// Strg+M: an empty matrix with one place.
    Matrix,
    /// The grid of the menu "Matrix einfügen": rows and columns.
    MatrixOf(usize, usize),
    /// The buttons for rows and columns, with the cursor in a matrix.
    Cells(Cells),
    /// A function from a menu, with this many empty places.
    Function(&'static str, usize),
    /// A keyword from the menu of symbolic calculation, with an arrow if there is none yet.
    Keyword(&'static str),
    /// Umschalt+Leertaste in a matrix: a column to the right of the cursor's.
    NewColumn,
    /// Tab in a matrix: the next place, a new row after the last.
    Tab,
    /// `expr →`
    Symbolic,
    /// Umschalt+Eingabe: a new keyword line below the current one above an arrow.
    NewLine,
    /// Toggle the literal subscript.
    Subscript,
    /// Turn the letter before the cursor into its Greek counterpart, or back.
    Greek,
    /// Insert a name such as `∞`.
    Name(&'static str),
    Not,
    /// `Strg+Ä`: the prime after a function, `f′`.
    Prime,
    /// `Strg+Umschalt+T` in math: the transpose `Aᵀ`.
    Transpose,
    /// `Strg+Umschalt+6`: the vector arrow over the selection, or a new factor.
    Vectorize,
    /// The bar of the complex conjugate.
    Conjugate,
    /// `Strg+Umschalt+^`: the bars `‖x‖`.
    Norm,
    /// The button `,`: as the key among arguments and in an index, elsewhere nothing.
    Comma,
    /// The button for an index: as the key `[`, but `□[□]` in an empty place, where that makes a matrix.
    Index,
    /// `Strg+Umschalt+Ö`: `≡`, a definition for the whole sheet.
    Global,
    /// `Strg+Umschalt+C`: the column `A⟨n⟩`.
    MatrixColumn,
    /// `Strg+Umschalt+R`: the row with a number.
    MatrixRow,
    Left,
    Right,
    Up,
    Down,
    /// Strg+← and Strg+→: the start or end of the operand, then of the next one.
    OperandLeft,
    OperandRight,
    Home,
    End,
    Backspace,
    Delete,
    /// Select the next larger part.
    Expand,
    /// Select the whole expression.
    SelectAll,
    /// Umschalt+arrow: extend the selection by the next operand, or take it back.
    SelectLeft,
    SelectRight,
    /// Umschalt+Pos1 and Umschalt+Ende: the ends of the number or name, nothing is selected.
    LeafStart,
    LeafEnd,
    /// Put an expression into the empty place or over the selection.
    Paste(Box<Expr>),
    Undo,
    Redo,
    /// A new x-y plot; only for the worksheet, nothing happens in a formula.
    Plot,
    /// A Mathcad key that Hypatia knows but cannot do yet.
    NotYet(&'static str),
}

/// What the buttons "Zeilen und Spalten" do at the cursor's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cells {
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
    /// Empty the place the cursor is in.
    Clear,
}
