use crate::Shortcut;
use hypatia_edit::Command;
use hypatia_model::{Op, Side};

/// What a German Mathcad shortcut does while editing math. `None`: not a math shortcut.
pub fn command(s: &Shortcut) -> Option<Command> {
    use Command::{
        Greek, Infix, Name, Not, NotYet, Plot, Prime, Redo, Subscript, Symbolic, Template, Undo,
    };
    Some(match (s.shift, s.base) {
        (false, '+') => Infix(Op::Equal),
        (false, '.') => Symbolic,
        (false, '-') => Subscript,
        (false, 'g') => Greek,
        (false, '9') => Infix(Op::LessOrEqual),
        (false, '0') => Infix(Op::GreaterOrEqual),
        (true, '1') => Not,
        (true, '2') => Infix(Op::Or),
        (true, '5') => Infix(Op::Xor),
        (true, '7') => Infix(Op::And),
        (true, 'z') => Name("∞"),
        (false, 'z') => Undo,
        (false, 'y') => Redo,
        (true, 'ö') => Command::Global,
        (false, '#') => Infix(Op::InlineDiv),
        (true, 'd') => Template(Op::Derivative),
        (false, 'd') => Template(Op::PartDerivative),
        (false, 'ä') => Prime,
        (true, 'i') => Template(Op::Integral),
        (true, '3') => Template(Op::Product),
        (true, '4') => Template(Op::Summation),
        (false, 'l') => Template(Op::Limit(Side::Both)),
        (false, 'm') => Command::Matrix,
        (true, 'c') => Command::MatrixColumn,
        (true, 'r') => Command::MatrixRow,
        (true, 't') => Command::Transpose,
        (true, 'u') => Infix(Op::Scale),
        (false, '8') => NotYet("Das Kreuzprodukt"),
        (true, '6') => Command::Vectorize,
        (true, '9') => Command::Conjugate,
        (true, '^') => Command::Norm,
        (false, 'q') => NotYet("Beschriftungen von Hand"),
        (false, 'j') => NotYet("Eigene Operatoren"),
        (false, '2') => Plot,
        (false, '6') => NotYet("Tabellen"),
        (false, '7') => NotYet("Lösungsblöcke"),
        (false, 'ü' | '´' | 'ß') | (true, '´' | 'ä' | 'ß' | 'ü') => NotYet("Programme"),
        _ => return None,
    })
}
