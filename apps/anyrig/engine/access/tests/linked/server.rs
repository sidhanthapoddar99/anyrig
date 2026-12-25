//! A machine at the fake provider that no ssh reaches, with its record, as a start leaves it.

use std::path::PathBuf;

use anyrig_access::{Access, Route};
use anyrig_base::{clock::Clock, home::Home, node::Node, random};
use anyrig_fake::{Fake, Machines, Operation, Trouble};
use anyrig_provider_contract::{Keys, Provider, link::Mark};
use anyrig_types::{id::NodeId, record::Record};

use crate::{
    rented,
    rig::{PATIENT, Rig},
};

pub(crate) const IS_OWN: bool = false;
pub(crate) const IS_LINKED: bool = true;

/// The machine behind the link. A test does to it what it does to the doors of a server with ssh.
pub(crate) struct Behind {
    fake: Fake,
    id: String,
    _machines: Machines,
}

pub(crate) struct More {
    /// The provider's own ID.
    pub(crate) id: String,
}

impl Behind {
    /// The home of its user.
    pub(crate) fn home(&self) -> PathBuf {
        self.fake.home_on(&self.id)
    }

    /// A program in here is found there before the system's own.
    pub(crate) fn programs(&self) -> PathBuf {
        self.fake.programs_on(&self.id)
    }

    /// How many connections were asked for since the start.
    pub(crate) fn taken(&self) -> usize {
        self.fake.calls(Operation::Link)
    }

    /// Every connection breaks now, and none is made until [`Rig::mend`].
    pub(crate) fn cut(&self) {
        self.fake.cut_links();
    }

    /// The connections go silent and stay open.
    pub(crate) fn freeze(&self) {
        self.fake.silence_links();
    }
}

impl Rig {
    pub(crate) async fn with(trouble: Option<Trouble>) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let fake = Fake::at(home.root());
        let machines = fake.work_over_a_link();
        let node = Node::load(&home).expect("a node").id;
        let (record, id) = rent(&home, &fake, &node).await;
        fake.count();
        let doors = Behind {
            fake: fake.clone(),
            id: id.clone(),
            _machines: machines,
        };
        match trouble {
            None => {}
            Some(Trouble::Silent) => doors.freeze(),
            Some(other) => panic!("a link has no {other:?}"),
        }
        Self::of(dir, home, fake, (record, doors, More { id }))
    }

    pub(crate) fn route(&self) -> Route<'_> {
        Route::rented(|| Ok(Box::new(self.fake.clone())))
    }

    /// New connections work again.
    pub(crate) fn mend(&self) {
        self.fake.mend_links();
    }
}

/// What a start does, without its proofs. It gives the provider's own ID too.
async fn rent(home: &Home, fake: &Fake, node: &NodeId) -> (Record, String) {
    let now = fake.now();
    let id = random::record_id(now).expect("an ID");
    let end = rented::end(now);
    let keys = Keys {
        login: String::new(),
        host: String::new(),
    };
    let order = rented::order(&id, end, keys, String::new());
    let machine = fake.start(&order).await.expect("started");
    let mark = Mark {
        server: id.clone(),
        project: None,
        asked_at: now,
        planned_end: end,
        pending: true,
    };
    let settled = Access::settle_in(home, PATIENT, (fake, &machine.id), &mark).await;
    settled.expect("the first contact");
    let its = machine.id.clone();
    (rented::record(node, id, now, machine), its)
}
