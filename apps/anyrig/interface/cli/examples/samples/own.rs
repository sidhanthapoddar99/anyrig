//! The person's own servers. Their addresses end in `.invalid`, which no network ever resolves, and their host keys are
//! invented ones in the right shape.

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    own::{Asked, Checked, OWN, OwnServer, Reach},
    record::{Body, Run},
    server::Account,
    specs::{Gpus, Specs},
};

use crate::{About, Samples};

/// Name, host key, its fingerprint, how it answered and when, in minutes from now.
const OWN_SERVERS: [(&str, &str, &str, Reach, i64); 3] = [
    (
        "homelab",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIIj1gaFqs+RaFt4Zx4jFWRqRRwwPDrMvLWsXpXc2bcqQ",
        "SHA256:sWw8prSzDgLp1AtGvDuOjZSNFzaSRcDEuxNT83wptr0",
        Reach::Reachable,
        -2,
    ),
    (
        "attic",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAvQDFIqJx1MjrYPcGpz0fEBR5tpf6TzLHo2OmxJCeKG",
        "SHA256:VYz6afNhmTFLNtBK1881ywXsgzR350n/2h/A5ZldxMI",
        Reach::NotReachable,
        -3 * 24 * 60,
    ),
    (
        "studio",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJe2TKKF3e2jHl8tH5IvTZnwbIIlHrrDat2lzdvzZ2pZ",
        "SHA256:TeSWZ6WGMeZlJseqo9nfxzvJ27SQ/MDoPvvOhYo29qw",
        Reach::AnotherHostKey,
        -8 * 24 * 60,
    ),
];

impl Samples<'_> {
    /// One that is on, one that is off and one that shows another host key.
    pub(super) fn own(&mut self) -> Result<(), Refusal> {
        for (name, host_key, fingerprint, reach, answered) in OWN_SERVERS {
            let is_big = name == "homelab";
            let checked = Checked {
                at: self.at(answered),
                system: Some("Linux, Ubuntu 26.04 LTS".to_owned()),
                specs: Specs {
                    cpus: Some(if is_big { 32 } else { 4 }),
                    memory_mib: Some(if is_big { 131_072 } else { 8_192 }),
                    // Nobody can tell for the last one, and the screens say so.
                    gpus: (name != "studio").then_some(Gpus::NONE),
                    arch: None,
                },
                free_memory_mib: Some(if is_big { 97_400 } else { 5_120 }),
                free_disk_mib: Some(if is_big { 1_404_000 } else { 61_000 }),
                load_percent: is_big.then_some(231),
                tools_missing: Some(Vec::new()),
                clock_off_seconds: Some(0),
            };
            let own = OwnServer {
                host_key: host_key.to_owned(),
                fingerprint: fingerprint.to_owned(),
                confirmed_at: self.at(-20 * 24 * 60),
                asked: Some(Asked {
                    at: self.at(-2),
                    reach,
                }),
                checked: Some(checked),
                forgotten_at: None,
            };
            let id = self.put_own(name, name, -20 * 24 * 60, Body::OwnServer(own))?;
            if !is_big {
                continue;
            }
            for (started, ended) in [(-26 * 60, Some(-22 * 60)), (-35, None)] {
                let run = Run {
                    folder: Some("~/anyrig-work/loom".to_owned()),
                    ended_at: ended.map(|ended| self.at(ended)),
                    exit_code: ended.map(|_| 0),
                    price_per_hour: Usd::parse("0.12"),
                    ..Run::new(id.clone(), vec!["cargo".to_owned(), "test".to_owned()])
                };
                self.put_own(name, "loom", started, Body::Run(run))?;
            }
        }
        Ok(())
    }

    fn put_own(
        &mut self,
        server: &str,
        name: &str,
        created: i64,
        body: Body,
    ) -> Result<RecordId, Refusal> {
        let about = About {
            name,
            description: "",
            project: "",
            account: Account {
                provider: OWN.to_owned(),
                profile: server.to_owned(),
                account_id: self.node.to_string(),
            },
            labels: BTreeMap::new(),
            created,
            changed: created,
        };
        self.put(about, body)
    }
}
