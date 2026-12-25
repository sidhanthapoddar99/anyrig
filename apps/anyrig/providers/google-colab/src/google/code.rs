//! The errors that all of Google's APIs share, by their name and by their number in gRPC.

/// The errors of gRPC that mean something here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Code {
    /// The request was wrong, so it was not carried out.
    Wrong,
    NotFound,
    AlreadyExists,
    NotAllowed,
    TooMany,
    /// Something that the request needs is not so.
    Precondition,
    NotOffered,
    NoLogin,
    /// Google does not say whether it was carried out.
    Unclear,
}

impl Code {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "INVALID_ARGUMENT" | "OUT_OF_RANGE" => Self::Wrong,
            "NOT_FOUND" => Self::NotFound,
            "ALREADY_EXISTS" => Self::AlreadyExists,
            "PERMISSION_DENIED" => Self::NotAllowed,
            "RESOURCE_EXHAUSTED" => Self::TooMany,
            "FAILED_PRECONDITION" => Self::Precondition,
            "UNIMPLEMENTED" => Self::NotOffered,
            "UNAUTHENTICATED" => Self::NoLogin,
            "CANCELLED" | "UNKNOWN" | "DEADLINE_EXCEEDED" | "ABORTED" | "INTERNAL"
            | "UNAVAILABLE" | "DATA_LOSS" => Self::Unclear,
            _ => return None,
        })
    }

    pub(crate) fn numbered(number: i64) -> Self {
        match number {
            3 | 11 => Self::Wrong,
            5 => Self::NotFound,
            6 => Self::AlreadyExists,
            7 => Self::NotAllowed,
            8 => Self::TooMany,
            9 => Self::Precondition,
            12 => Self::NotOffered,
            16 => Self::NoLogin,
            _ => Self::Unclear,
        }
    }
}
