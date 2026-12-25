//! What the service does about a server whose end has passed, while no page is open.

use anyrig_actions::overdue::Overdue;
use jiff::SignedDuration;

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_ended_by_itself_is_closed_without_anybody_asking() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let id = rig.started(&token, "demo").await;
    let overdue = crate::overdue::look(&rig.app, Overdue::default()).await;
    let shown = |rig: &Rig| {
        let snapshot = rig.app.inventory.read().expect("read");
        let server = snapshot.servers.iter().find(|one| one.id.as_str() == id);
        server.expect("the server").open
    };
    assert!(shown(&rig));
    rig.fake.pass_time(SignedDuration::from_hours(3));
    crate::overdue::look(&rig.app, overdue).await;
    assert!(!shown(&rig));
}
