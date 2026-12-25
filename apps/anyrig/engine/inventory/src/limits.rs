//! How much of each cap is taken, as the faces show it.

use anyrig_caps::{Taken, UnitsTaken};
use anyrig_types::units::number;

use crate::view::{Limit, Span, UnitsLimit};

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

impl From<UnitsTaken> for UnitsLimit {
    fn from(taken: UnitsTaken) -> Self {
        Self {
            left: taken.left().map(number),
            cap: taken.cap.map(number),
            used: number(taken.used),
            reserved: number(taken.reserved),
            account: taken.account,
            unit: taken.unit,
            at_least: taken.at_least,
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
