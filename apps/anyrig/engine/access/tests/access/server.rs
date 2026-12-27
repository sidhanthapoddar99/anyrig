//! A server at the fake provider with its record, as a start leaves it.

use anyrig_access::{Access, Route, boot};
use anyrig_base::{clock::Clock, home::Home, node::Node, random};
use anyrig_fake::{Doors, Fake, Operation, Trouble};
use anyrig_provider_contract::Provider;
use anyrig_types::{id::NodeId, record::Record};

use crate::{
    rented,
    rig::{PATIENT, Rig},
};

pub(crate) const IS_OWN: bool = false;
pub(crate) const IS_LINKED: bool = false;
pub(crate) type Behind = Doors;

pub(crate) struct More {
    /// The key that opens the server.
    pub(crate) login: String,
}

impl Rig {
    pub(crate) async fn with(trouble: Option<Trouble>) -> Self {
        Self::make(trouble, false).await
    }

    /// Its server has a timer inside that ends it.
    pub(crate) async fn timed(trouble: Option<Trouble>) -> Self {
        Self::make(trouble, true).await
    }

    async fn make(trouble: Option<Trouble>, is_timed: bool) -> Self {
        let dir = tempfile::tempdir_in(anyrig_fake::temporary()).expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let fake = Fake::at(home.root());
        let doors = fake.answer_ssh(1);
        if is_timed {
            fake.end_by_timers_inside();
        }
        let node = Node::load(&home).expect("a node").id;
        if let Some(trouble) = trouble {
            fake.make_trouble(Operation::Start, trouble);
        }
        let (record, login) = rent(&home, &fake, &node, is_timed).await;
        Self::of(dir, home, fake, (record, doors, More { login }))
    }

    #[expect(clippy::unused_self, reason = "the other kinds of server need it")]
    pub(crate) const fn route(&self) -> Route<'_> {
        Route::ssh()
    }

    pub(crate) fn access(&self) -> Access {
        Access::new(&self.home, &self.record.id, PATIENT)
    }

    /// New connections always work again over ssh.
    #[expect(clippy::unused_self, reason = "a link needs it")]
    pub(crate) const fn mend(&self) {}
}

/// What a start does, without its proofs.
async fn rent(home: &Home, fake: &Fake, node: &NodeId, is_timed: bool) -> (Record, String) {
    let now = fake.now();
    let id = random::record_id(now).expect("an ID");
    let access = Access::new(home, &id, PATIENT);
    let end = rented::end(now);
    let keys = access.make_keys().await.expect("keys");
    let boot = boot(&id, &keys, is_timed.then_some(end), false);
    let order = rented::order(&id, end, keys, boot);
    let login = order.keys.login.clone();
    let machine = fake.start(&order).await.expect("started");
    // One that turned itself off while it booted has none.
    if let Some(address) = fake.address(&machine.id).await.expect("an answer") {
        access.point_at(&address).expect("written");
    }
    access.drop_host_key().expect("deleted");
    let record = rented::record(node, id, now, machine);
    (record, login)
}
