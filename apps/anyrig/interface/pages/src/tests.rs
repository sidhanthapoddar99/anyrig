use std::collections::BTreeSet;

use super::*;

fn pages() -> impl Iterator<Item = (&'static Section, &'static Page)> {
    SECTIONS
        .iter()
        .flat_map(|section| section.pages.iter().map(move |page| (section, page)))
}

#[test]
fn every_page_has_an_address_of_its_own() {
    let mut seen = BTreeSet::new();
    for (section, page) in pages() {
        let address = format!("/{}/{}", section.id, page.id);
        assert_eq!(find(&address), Some((section, page)), "{address}");
        assert!(seen.insert(address.clone()), "{address} stands twice");
        assert!(
            address
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'/' || b == b'-'),
            "{address}"
        );
    }
    for wrong in ["", "/", "nothing", "servers/nothing", "servers/past/more"] {
        assert_eq!(find(wrong), None, "{wrong:?}");
    }
    assert_eq!(find("servers"), find("servers/running"));
}

#[test]
fn every_section_has_a_key_of_its_own_and_its_group_in_one_piece() {
    let keys: BTreeSet<_> = SECTIONS.iter().map(|section| section.key).collect();
    assert_eq!(keys.len(), SECTIONS.len());
    let mut groups: Vec<_> = SECTIONS.iter().map(|section| section.group).collect();
    groups.dedup();
    let once: BTreeSet<_> = groups.iter().collect();
    assert_eq!(once.len(), groups.len(), "a group stands in two places");
}

#[test]
fn a_planned_page_says_what_it_will_hold() {
    for (section, page) in pages() {
        assert!(page.question.ends_with('?'), "{}", page.question);
        let State::Planned(plan) = page.state else {
            continue;
        };
        let place = format!("{}/{}", section.id, page.id);
        assert_ne!(phase(plan.phase), "later", "{place}");
        assert!((1..=3).contains(&plan.says.len()), "{place}");
        assert!(!plan.parts.is_empty(), "{place}");
        for part in plan.parts {
            let (rows, columns) = match part {
                Part::Settings { rows, .. } => (*rows, 1),
                Part::Switches { rows, columns, .. } => (*rows, columns.len()),
                Part::Table { columns, .. } => {
                    assert!(columns.len() >= 3, "{place}");
                    continue;
                }
                Part::Points { points, .. } => {
                    assert!(!points.is_empty(), "{place}");
                    continue;
                }
            };
            for row in rows {
                assert_eq!(row.starts.len(), columns, "{place}: {}", row.name);
            }
        }
    }
}
