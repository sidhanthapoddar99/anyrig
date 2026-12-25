//! What the tests here share.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyrig_base::{files, home::Home, pace::Pace};
use anyrig_fake::{Fake, NAME};

use crate::Providers;

/// Only the fake provider, whose clock counts too.
pub(crate) const PROVIDERS: Providers = Providers {
    names: &[NAME],
    title: |name| name,
    is_built: |_| true,
    is_tried: |_| false,
    open: |_, profile, _, home| Ok(Box::new(Fake::at(home.root()).with_login(profile))),
    policy: |_| None,
    clock: |home| Box::new(Fake::at(home)),
    // Well below the time that a look has once the ends beside it are over, or it is cut off before it can say that
    // no answer came.
    answer: Duration::from_secs(3),
    wake: |_| {},
};

/// The provider has asked every program of this home to slow down, for longer than a test takes.
pub(crate) fn slow_down(home: &Home) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let until = now.expect("a clock").as_millis() + 50_000;
    let told = format!("{{\"until\":{until},\"pause\":50000}}");
    let file = home.answer("pace-fake-p");
    files::write_private(&file, told.as_bytes()).expect("written");
    let rest = Pace::of(home, NAME, "p").rest();
    assert!(!rest.is_zero(), "that is the file");
}
