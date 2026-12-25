//! How much of each cap is taken, as the faces show it.

use anyrig_caps::Taken;

use crate::view::{Limit, Span};

impl From<Taken> for Limit {
    fn from(taken: Taken) -> Self {
        Self {
            left: taken.left(),
            at_least: taken.doubt.is_some(),
            account: taken.account,
            project: taken.project,
            span: taken.span.into(),
            cap: taken.cap,
            used: taken.used,
            reserved: taken.reserved,
        }
    }
}

impl From<anyrig_caps::Span> for Span {
    fn from(span: anyrig_caps::Span) -> Self {
        match span {
            anyrig_caps::Span::Day => Self::Day,
            anyrig_caps::Span::Month => Self::Month,
        }
    }
}
