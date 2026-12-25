//! A cloud with a stand-in for AWS in front of it.

use std::path::PathBuf;

use anyrig_aws::Aws;
use anyrig_aws_stand_in::{StandIn, aws};
use anyrig_base::{clock::Clock, files, random};
use anyrig_fake::{Fake, REGION, TYPE};
use anyrig_provider_contract::{Keys, Label, Machine, Order, Provider};
use anyrig_types::server::Capacity;
use jiff::SignedDuration;

pub(crate) struct Rig {
    pub(crate) stand_in: StandIn,
    pub(crate) fake: Fake,
    pub(crate) aws: Aws,
    pub(crate) home: PathBuf,
    _dir: tempfile::TempDir,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = dir.path().join("home");
        files::private_folder(&home).expect("made");
        let fake = Fake::at(&home);
        let stand_in = StandIn::open(&fake, &home);
        Self {
            aws: aws(&fake, &home),
            stand_in,
            fake,
            home,
            _dir: dir,
        }
    }

    /// The same account, as the next command opens it.
    pub(crate) fn again(&self) -> Aws {
        aws(&self.fake, &self.home)
    }

    pub(crate) fn order(&self) -> Order {
        let now = self.fake.now();
        let end = now + SignedDuration::from_hours(4);
        let second = end.as_second().to_string();
        Order {
            tag: random::record_id(now).expect("an ID"),
            name: "trial & error".to_owned(),
            project: Some("loom <bench>".to_owned()),
            server_type: TYPE.to_owned(),
            region: REGION.to_owned(),
            capacity: Capacity::OnDemand,
            end,
            keys: Keys {
                login: String::new(),
                host: String::new(),
            },
            boot: format!(
                "#cloud-config\n{}\n",
                serde_json::json!({ "bootcmd": [["sh", "-c", "x + y = é", "anyrig", "boot", "x", second, "x"]] })
            ),
            wishes: anyrig_provider_contract::Wishes::default(),
        }
    }

    pub(crate) async fn start(&self) -> Machine {
        self.aws.start(&self.order()).await.expect("started")
    }

    /// For something that is kept without a server.
    pub(crate) fn label(&self) -> Label {
        Label {
            tag: random::record_id(self.fake.now()).expect("an ID"),
            name: "tools & caches".to_owned(),
            project: None,
            until: None,
        }
    }

    /// How often AWS was asked for this.
    pub(crate) fn times(&self, action: &str) -> usize {
        self.stand_in
            .asked()
            .iter()
            .filter(|asked| *asked == action)
            .count()
    }
}
