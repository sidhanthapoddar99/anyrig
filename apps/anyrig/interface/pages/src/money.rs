//! What it costs, and what can be had for the money.

use crate::{Page, Part, Plan, Section, State, ready, row};

pub(crate) const SPENDING: Section = Section {
    id: "spending",
    title: "Spending",
    group: "Money",
    key: '5',
    pages: &[
        ready("cost", "Cost", "What did I spend, and on what?"),
        ready(
            "limits",
            "Limits",
            "How much may be spent, and how much is left?",
        ),
        ready(
            "still-billing",
            "Still billing",
            "What costs money although no server runs?",
        ),
        ready("bill", "Real bill", "What does the provider say I owe?"),
        ready(
            "credits",
            "Credits",
            "Which credits are left, and when do they expire?",
        ),
        ready("reports", "Reports", "Where did the time and the money go?"),
        Page {
            id: "budgets",
            title: "Alerts and budgets",
            question: "Who warns me, and who may spend what?",
            state: State::Planned(Plan {
                phase: 4,
                says: &[
                    "A budget for each project, a warning before a cap, and a choice of what happens when one is reached.",
                ],
                parts: &[Part::Settings {
                    title: "Budgets",
                    rows: &[
                        row(
                            "Per project",
                            "The most a project may spend in a month",
                            &["no limit"],
                        ),
                        row("Warn me at", "A share of the cap", &["80%"]),
                        row(
                            "When a cap is reached",
                            "Start nothing new, or also end what runs",
                            &["start nothing new"],
                        ),
                        row(
                            "Traffic out",
                            "Count what leaves the provider, because it is billed too",
                            &["on"],
                        ),
                    ],
                }],
            }),
        },
    ],
};

pub(crate) const CATALOG: Section = Section {
    id: "catalog",
    title: "Catalog",
    group: "Money",
    key: '6',
    pages: &[
        ready(
            "types",
            "Machine types",
            "Which machines can I rent, and at what price?",
        ),
        Page {
            id: "regions",
            title: "Regions",
            question: "Where can I start a server?",
            state: State::Planned(Plan {
                phase: 3,
                says: &[
                    "Which regions each account has turned on, and which machines exist there.",
                ],
                parts: &[Part::Table {
                    title: "Regions",
                    columns: &[
                        "Region",
                        "Provider",
                        "Turned on",
                        "Machine types",
                        "Cheapest GPU",
                    ],
                }],
            }),
        },
        Page {
            id: "prices",
            title: "Price history",
            question: "Is this a good price?",
            state: State::Planned(Plan {
                phase: 3,
                says: &[
                    "Prices over time, for Spot above all, so that a job can wait for a better one.",
                ],
                parts: &[Part::Table {
                    title: "Prices",
                    columns: &["Type", "Region", "Now", "Lowest", "Highest", "Taken back"],
                }],
            }),
        },
        Page {
            id: "choose",
            title: "Where to run",
            question: "Which machine fits this job best?",
            state: State::Planned(Plan {
                phase: 3,
                says: &[
                    "Say what the job needs, and anyrig names the machine and the account, with its reason.",
                    "Your own servers come first, then credits that expire soonest, then the lowest price.",
                ],
                parts: &[Part::Table {
                    title: "Choices",
                    columns: &["Machine", "Account", "Price", "Reason"],
                }],
            }),
        },
        Page {
            id: "quotas",
            title: "Quotas",
            question: "How much does each provider let me rent?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "What each account may use at once, how much of it is in use, and how to ask for more.",
                ],
                parts: &[Part::Table {
                    title: "Quotas",
                    columns: &["Account", "Region", "What", "In use", "Allowed"],
                }],
            }),
        },
    ],
};
