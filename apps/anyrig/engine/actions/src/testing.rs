//! What the tests here share.

use anyrig_fake::{Fake, NAME};

use crate::Providers;

/// Only the fake provider, whose clock counts too.
pub(crate) const PROVIDERS: Providers = Providers {
    names: &[NAME],
    title: |name| name,
    is_built: |_| true,
    is_tried: |_| false,
    open: |_, _, home| Ok(Box::new(Fake::at(home))),
    policy: |_| None,
    clock: |home| Box::new(Fake::at(home)),
};
