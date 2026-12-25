use super::*;

fn own(at: u64, name: &str) -> Own {
    Own {
        name: name.to_owned(),
        alias: RecordId::from_parts(at, [1; 10]),
        address: Address {
            host: format!("{name}.example.com"),
            port: 22,
            user: "sid".to_owned(),
        },
        login: Login::Key("/tmp/a b%h/key".into()),
        known: Some(Known {
            key: format!("ssh-ed25519 {}", "A".repeat(68)),
            fingerprint: "SHA256:abc".to_owned(),
        }),
        via: None,
        tunnel: None,
    }
}

/// A stranger gets nothing of the person before somebody has confirmed the host key.
#[test]
fn a_first_look_offers_nothing_and_work_needs_a_confirmed_key() {
    let mut server = own(1, "homelab");
    let work = server.config().expect("a config");
    assert!(work.contains("IdentityFile \"/tmp/a b%%h/key\"\n  IdentitiesOnly yes"));
    assert!(work.contains("StrictHostKeyChecking yes") && !work.contains("accept-new"));
    server.known = None;
    let refusal = server.config().expect_err("not confirmed");
    assert_eq!(refusal.cause, Cause::NotConfirmed);
    let look = server.look_config("seen").expect("a config");
    for line in [
        "IdentityAgent none",
        "PubkeyAuthentication no",
        "ForwardAgent no",
    ] {
        assert!(look.contains(line), "{line}");
    }
    assert!(!look.contains("/tmp/a b"), "{look}");
}

/// Nothing of the first block counts for the second.
#[test]
fn the_one_in_between_is_held_as_strictly() {
    let mut server = own(1, "inner");
    server.via = Some(Box::new(own(2, "outer")));
    let text = server.config().expect("a config");
    let (first, second) = text.split_once("Host gate\n").expect("two blocks");
    assert!(first.contains("  ProxyJump gate\n") && !second.contains("ProxyJump"));
    for line in [
        "StrictHostKeyChecking yes",
        "ForwardAgent no",
        "ControlPath none",
    ] {
        assert!(second.contains(line), "{line}");
    }
    assert_eq!(server.known_hosts(true).expect("keys").lines().count(), 2);
}

#[test]
fn nothing_free_becomes_a_line() {
    for host in ["a\n  ProxyCommand x", "%h", "-l", "", "a b"] {
        let mut server = own(1, "homelab");
        server.address.host = host.to_owned();
        assert!(server.config().is_err(), "{host:?}");
    }
    for path in ["/a\nInclude x", "/a\"b", "/${X}", "key"] {
        let mut server = own(1, "homelab");
        server.login = Login::Key(path.into());
        assert!(server.config().is_err(), "{path:?}");
    }
}
