use hypatia_model::Ident;
use std::fmt::{Display, Formatter, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Undefined(Ident),
    Placeholder,
    NotAFunction(Ident),
    ArgCount {
        name: String,
        got: usize,
    },
    /// A number was needed.
    NotANumber,
    DivisionByZero,
    /// Outside a function's domain.
    Domain {
        name: String,
        rule: String,
    },
    /// The true result is complex, which Hypatia cannot represent yet.
    Complex,
    Overflow,
    /// The sizes of matrices do not fit.
    Dimension,
    Singular,
    TooDeep,
    /// Given up, see `kept`: never the result of a formula.
    Stopped,
    /// `:=` for a name that `≡` defines.
    Global(Ident),
    /// More than one `≡` for a name: none of them holds.
    GlobalTwice(Ident),
    /// More than one range variable in one trace of a plot.
    TooManyRanges,
    /// These range variables cannot be where they are: more than one before `→`, or in the limits of a
    /// sum.
    Ranges(Vec<Ident>),
    /// A trace cannot be drawn; the text says why.
    Plot(&'static str),
    /// Understood in the file, but not evaluated yet.
    Unsupported(&'static str),
    /// The symbolic engine could not do it; the text says why.
    Symbolic(String),
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Error::Undefined(n) => write!(f, "Diese Variable ist nicht definiert: {n}"),
            Error::Placeholder => f.write_str("Hier fehlt noch etwas (leerer Platzhalter)."),
            Error::NotAFunction(n) => write!(f, "{n} ist keine Funktion."),
            Error::ArgCount { name, got } => {
                write!(f, "{name}: falsche Anzahl von Argumenten ({got}).")
            }
            Error::NotANumber => f.write_str("Hier wird eine Zahl erwartet."),
            Error::DivisionByZero => f.write_str("Division durch null."),
            Error::Domain { name, rule } => write!(f, "{name}: ungültiges Argument ({rule})."),
            Error::Complex => f.write_str("Komplexes Ergebnis: geht hier noch nicht."),
            Error::Overflow => f.write_str("Das Ergebnis ist zu groß."),
            Error::Dimension => f.write_str("Größen der Matrizen passen nicht zusammen."),
            Error::Singular => f.write_str("Die Matrix ist singulär."),
            Error::Global(n) => {
                write!(f, "{n} ist schon mit ≡ für das ganze Blatt definiert, := geht dann nicht.")
            }
            Error::GlobalTwice(n) => write!(f, "{n} ist mehr als einmal mit ≡ definiert."),
            Error::TooManyRanges => f.write_str("Zu viele Bereichsvariablen in einer Spur."),
            Error::Ranges(names) => {
                let names: Vec<String> = names.iter().map(|n| format!("„{n}“")).collect();
                let s = if names.len() == 1 { "Bereichsvariable" } else { "Bereichsvariablen" };
                write!(f, "Vor → geht hier nicht: {s} {}.", names.join(", "))
            }
            Error::Plot(why) => f.write_str(why),
            Error::TooDeep => f.write_str("Zu tief verschachtelt (endlose Rekursion?)."),
            Error::Stopped => f.write_str("Abgebrochen."),
            Error::Unsupported(what) => write!(f, "Noch nicht unterstützt: {what}"),
            Error::Symbolic(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}
