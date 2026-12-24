//! How much of each cap is taken, as the faces show it.

use anyrig_caps::Taken;

use crate::view::{Limit, Span};

impl From<Taken> for Limit {
    fn from(taken: Taken) -> Self {
        Self {
            left: taken.left(),
            at_least: taken.doubt.is_some(),
            account: taken.account,
            span: match taken.span {
                anyrig_caps::Span::Day => Span::Day,
                anyrig_caps::Span::Month => Span::Month,
            },
            cap: taken.cap,
            used: taken.used,
            reserved: taken.reserved,
        }
    }
}
