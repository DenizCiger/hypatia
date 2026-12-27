use std::fmt;

/// Everything that can go wrong while reading an `.mcdx`. Malformed input always ends up here,
/// never in a panic. The words are for the user.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    /// An XML part that is not well-formed.
    Xml {
        part: String,
        source: roxmltree::Error,
    },
    /// A part that is not valid UTF-8.
    Utf8 {
        part: String,
    },
    /// A part with a password.
    Locked,
    /// A part the file must contain is not in the package.
    MissingPart(String),
    /// A zip entry would expand beyond the size limit.
    TooLarge {
        part: String,
        limit: u64,
    },
    /// A number (or other attribute value) that does not parse.
    BadValue {
        what: String,
        value: String,
    },
    /// A required attribute is missing.
    MissingAttr {
        element: String,
        attr: String,
    },
    /// Required structure is missing (no root element, unknown relationship id, ...).
    Structure(String),
    /// Expression nesting deeper than the limit.
    TooDeep {
        limit: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            // (as Mathcad says it)
            Error::Zip(_) => {
                write!(f, "Das ist kein Mathcad-Arbeitsblatt, oder die Datei ist beschädigt.")
            }
            Error::Xml { part, source } => write!(f, "{part} ist beschädigt ({source})."),
            Error::Utf8 { part } => write!(f, "{part} ist beschädigt (kein UTF-8)."),
            Error::Locked => write!(f, "Die Datei ist mit einem Kennwort geschützt."),
            Error::MissingPart(p) => {
                write!(f, "Das ist kein Mathcad-Arbeitsblatt: {p} fehlt darin.")
            }
            Error::TooLarge { part, limit } => {
                write!(f, "{part} ist zu groß (mehr als {} MB).", limit >> 20)
            }
            Error::BadValue { what, value } => write!(f, "Falscher Wert für {what}: {value:?}."),
            Error::MissingAttr { element, attr } => write!(f, "In <{element}> fehlt {attr}."),
            Error::Structure(s) => write!(f, "Unbekannter Aufbau: {s}."),
            Error::TooDeep { limit } => {
                write!(f, "Eine Formel ist mehr als {limit}-fach verschachtelt.")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::Zip(e) => Some(e),
            Error::Xml { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::Zip(e)
    }
}
