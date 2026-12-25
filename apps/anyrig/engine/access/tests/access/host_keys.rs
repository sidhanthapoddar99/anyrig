//! After the first connection the server has a host key that never left it.

use std::fs;

use anyrig_types::cause::Cause;

use crate::rig::Rig;

#[tokio::test]
async fn from_then_on_only_the_new_host_key_is_taken() {
    let rig = Rig::new().await;
    let known = rig.home.keys(&rig.record.id).join("known-hosts");
    let on_server = rig.doors.root().join("etc/ssh/ssh_host_ed25519_key");
    let read = |path| fs::read_to_string(path).expect("read");
    let (known_before, key_before) = (read(&known), read(&on_server));
    rig.run(&["true"]).await;

    rig.access().renew_host_key().await.expect("renewed");
    let known_now = read(&known);
    assert_ne!(known_now, known_before);
    assert_eq!(known_now.lines().count(), 1, "the first one is forgotten");
    assert_ne!(read(&on_server), key_before);
    let folder = on_server.parent().expect("its folder");
    let left = fs::read_dir(folder).expect("read").flatten();
    let mut left: Vec<_> = left.map(|one| one.file_name()).collect();
    left.sort();
    assert_eq!(left, ["ssh_host_ed25519_key", "ssh_host_ed25519_key.pub"]);
    assert_eq!(rig.run(&["echo", "hi"]).await.1, "hi\n");

    // Whoever read the first one from the data of the start is not the server.
    fs::write(&on_server, key_before).expect("written");
    rig.doors.cut();
    let refusal = rig.try_run(&["true"]).await.expect_err("a stranger");
    assert_eq!(refusal.cause, Cause::HostKey, "{refusal:?}");
}

/// The server uses its new key, and nobody here heard of it.
#[tokio::test]
async fn a_server_whose_answer_is_lost_can_still_be_reached() {
    let rig = Rig::new().await;
    replace(&rig, "systemctl", "#!/bin/sh\nexit 1\n");
    let on_server = rig.doors.root().join("etc/ssh/ssh_host_ed25519_key");
    let before = fs::read(&on_server).expect("read");
    rig.access().renew_host_key().await.expect_err("no answer");
    assert_ne!(fs::read(&on_server).expect("read"), before);
    rig.doors.cut();
    assert_eq!(rig.run(&["echo", "hi"]).await.1, "hi\n");
}

/// Puts another program in the place of one that root runs on the server.
fn replace(rig: &Rig, name: &str, text: &str) {
    let program = rig.doors.programs().with_file_name("as-root").join(name);
    fs::write(&program, text).expect("written");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o700);
    fs::set_permissions(program, mode).expect("chmod");
}

#[tokio::test]
async fn a_server_that_makes_no_new_key_is_refused() {
    let rig = Rig::new().await;
    let known = rig.home.keys(&rig.record.id).join("known-hosts");
    let before = fs::read(&known).expect("read");
    for text in [
        "#!/bin/sh\necho no >&2\nexit 1\n",
        "#!/bin/sh\necho '* ssh-ed25519 AAAA' >\"$8.pub\"\n",
    ] {
        replace(&rig, "ssh-keygen", text);
        let refusal = rig.access().renew_host_key().await.expect_err("refused");
        assert_eq!(refusal.cause, Cause::HostKey, "{refusal:?}");
        assert_eq!(fs::read(&known).expect("read"), before);
    }
    rig.run(&["true"]).await;
}
