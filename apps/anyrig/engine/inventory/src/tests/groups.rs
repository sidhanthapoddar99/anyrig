//! The servers that belong together, and what they cost together.

use anyrig_types::server::Group;

use super::*;
use crate::view::GroupView;

const NAME: &str = "nightly";

impl Rig {
    /// Gives a server the label of a group, and its place in the request that asked for it.
    fn label(&self, id: &RecordId, label: &str, place: Option<(&RecordId, u32, u32)>) {
        let store = Store::open(self.inventory.home()).expect("the store");
        let mut records = store.list(false).expect("read").sound.into_iter();
        let mut record = records.find(|one| one.id == *id).expect("the server");
        let labels = &mut record.labels;
        labels.insert(Group::LABEL.to_owned(), label.to_owned());
        if let Body::Server(server) = &mut record.body {
            server.group = place.map(|(first, number, asked)| Group {
                id: first.clone(),
                name: label.to_owned(),
                number,
                asked,
            });
        }
        let written = store.write(|write| write.put(&record));
        written.expect("written");
    }

    /// Two dollars an hour, eight set aside, begun two hours ago.
    fn one(&self, end: &str, gone: Option<(&str, &str)>) -> RecordId {
        self.server("one", "2026-12-01T17:00:00Z", end, gone)
    }
}

const SOON: &str = "2026-12-01T21:00:00Z";
const LATE: &str = "2026-12-01T22:00:00Z";

#[test]
fn a_group_says_what_its_servers_cost_together() {
    let rig = Rig::new("");
    let third = rig.one(SOON, Some(("2026-12-01T18:00:00Z", "2")));
    let first = rig.one(LATE, None);
    let second = rig.one(SOON, None);
    for (number, id) in [(1, &first), (2, &second), (3, &third)] {
        rig.label(id, NAME, Some((&first, number, 4)));
    }
    let groups = rig.read().groups;
    let expected = GroupView {
        name: NAME.to_owned(),
        // As they were asked for, whichever ends first and whichever is gone.
        servers: vec![first, second, third],
        open_servers: 2,
        asked: Some(4),
        // The one that is gone costs nothing more, and what it cost still counts.
        price_per_hour: usd("4"),
        cost_so_far: Some(usd("10")),
        most_it_can_cost: Some(usd("18")),
        first_end: at(SOON),
    };
    assert_eq!(groups, [expected]);
}

#[test]
fn yesterday_s_group_of_the_same_name_is_not_part_of_today_s() {
    let rig = Rig::new("");
    let gone = Some(("2026-12-01T18:00:00Z", "2"));
    let (old, older) = (rig.one(SOON, gone), rig.one(SOON, gone));
    rig.label(&old, NAME, Some((&old, 1, 2)));
    rig.label(&older, NAME, Some((&old, 2, 2)));
    assert_eq!(rig.read().groups, []);

    let new = rig.one(SOON, None);
    rig.label(&new, NAME, Some((&new, 1, 1)));
    let groups = rig.read().groups;
    assert_eq!(groups[0].servers, [new]);
    assert_eq!(groups[0].cost_so_far, Some(usd("4")));
}

#[test]
fn servers_that_were_started_one_by_one_are_a_group_by_their_label() {
    let rig = Rig::new("");
    let (alone, of_two) = (rig.one(LATE, None), rig.one(SOON, None));
    rig.label(&alone, NAME, None);
    rig.label(&of_two, NAME, Some((&of_two, 1, 2)));
    let other = rig.one("2026-12-01T20:00:00Z", None);
    rig.label(&other, "another", None);
    rig.one(SOON, None);
    let groups = rig.read().groups;
    let names: Vec<_> = groups.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(
        names,
        ["another", NAME],
        "the one that ends first is on top"
    );
    assert_eq!(groups[1].servers.len(), 2);
    // Two were asked for in one request and one alone, so no number says how many there should be.
    assert_eq!(groups[1].asked, None);
    assert_eq!(groups[0].asked, None);
}

#[test]
fn one_cost_that_cannot_be_told_leaves_the_sum_untold() {
    let rig = Rig::new("");
    let (known, not_known) = (rig.one(SOON, None), rig.one(SOON, None));
    rig.label(&known, NAME, None);
    rig.label(&not_known, NAME, None);
    rig.damage(&rig.reservation(&not_known), "body = '{'");
    let group = rig.read().groups.remove(0);
    assert_eq!(group.most_it_can_cost, None);
    assert_eq!(group.price_per_hour, usd("4"));
}
