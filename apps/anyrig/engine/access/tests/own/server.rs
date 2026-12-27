//! A person's own server with its record, as adding it leaves it.

use std::{collections::BTreeMap, env, os::unix::process::CommandExt, process::Command};

use anyrig_access::{Access, Entry, Known, Login, Own, Route};
use anyrig_base::{clock::Clock, home::Home, node::Node, random};
use anyrig_fake::{Fake, OwnServers, PRICE, Trouble};
use anyrig_provider_contract::Address;
use anyrig_types::{
    id::NodeId,
    own::{OWN, OwnServer},
    record::{Body, RECORD_VERSION, Record},
    server::Account,
};

use crate::rig::{PATIENT, Rig};

pub(crate) const IS_OWN: bool = true;
pub(crate) const IS_LINKED: bool = false;
pub(crate) type Behind = OwnServers;
/// What config.toml would say of it.
pub(crate) type More = Entry;

impl Rig {
    /// The clock is that of the fake here too.
    pub(crate) async fn with(trouble: Option<Trouble>) -> Self {
        without_an_agent();
        let dir = tempfile::tempdir_in(anyrig_fake::temporary()).expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let fake = Fake::at(home.root());
        // The second one stands in between, for the tests that go through it.
        let servers = OwnServers::new(dir.path(), 2);
        match trouble {
            None => {}
            Some(Trouble::Silent) => servers.silence(0),
            Some(other) => panic!("an own server has no {other:?}"),
        }
        let node = Node::load(&home).expect("a node").id;
        let record = added(&servers, &node, fake.now());
        let entry = Entry {
            way: way_to(&servers, 0, &record),
            folder: "~/work".to_owned(),
            price_per_hour: PRICE,
        };
        Self::of(dir, home, fake, (record, servers, entry))
    }

    pub(crate) fn route(&self) -> Route<'_> {
        Route::own(Ok(self.more.clone()))
    }

    pub(crate) fn access(&self) -> Access {
        Access::to_own(&self.home, &self.more.way, PATIENT)
    }

    /// New connections always work again over ssh.
    #[expect(clippy::unused_self, reason = "a link needs it")]
    pub(crate) const fn mend(&self) {}
}

/// Begins this program again without the ssh agent of whoever runs the tests. `ssh` would ask it for its keys.
fn without_an_agent() {
    if env::var_os("SSH_AUTH_SOCK").is_some() {
        let mut again = Command::new(env::current_exe().expect("this program"));
        again
            .args(env::args_os().skip(1))
            .env_remove("SSH_AUTH_SOCK");
        panic!("{}", again.exec());
    }
}

/// The way to the server with this number.
pub(crate) fn way_to(servers: &OwnServers, at: usize, record: &Record) -> Own {
    let ssh = servers.ssh(at);
    let (user, place) = ssh.split_once('@').expect("a user");
    let (host, port) = place.split_once(':').expect("a port");
    Own {
        name: record.name.clone(),
        alias: record.id.clone(),
        address: Address {
            host: host.to_owned(),
            port: port.parse().expect("a port"),
            user: user.to_owned(),
        },
        login: Login::Key(servers.login()),
        known: Some(Known {
            key: servers.host_key(at),
            fingerprint: servers.fingerprint(at),
        }),
        via: None,
        tunnel: None,
    }
}

/// What adding an own server writes down.
fn added(servers: &OwnServers, node: &NodeId, now: jiff::Timestamp) -> Record {
    Record {
        version: RECORD_VERSION,
        id: random::record_id(now).expect("an ID"),
        owner: node.clone(),
        requester: node.clone(),
        name: "demo".to_owned(),
        description: String::new(),
        project: Some("loom".to_owned()),
        account: Account {
            provider: OWN.to_owned(),
            profile: "demo".to_owned(),
            account_id: node.to_string(),
        },
        labels: BTreeMap::new(),
        created_at: now,
        changed_at: now,
        body: Body::OwnServer(OwnServer {
            host_key: servers.host_key(0),
            fingerprint: servers.fingerprint(0),
            confirmed_at: now,
            asked: None,
            checked: None,
            forgotten_at: None,
        }),
    }
}
