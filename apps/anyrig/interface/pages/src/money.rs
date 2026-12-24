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
        Page {
            id: "bill",
            title: "Real bill",
            question: "What does the provider say I owe?",
            state: State::Planned(Plan {
                phase: 3,
                says: &[
                    "The cost on the other pages is anyrig's own count. Here it meets the provider's bill, and every difference is named.",
                ],
                parts: &[Part::Table {
                    title: "Bills",
                    columns: &[
                        "Account",
                        "Month",
                        "anyrig's count",
                        "The bill",
                        "Difference",
                    ],
                }],
            }),
        },
        Page {
            id: "credits",
            title: "Credits",
            question: "Which credits are left, and when do they expire?",
            state: State::Planned(Plan {
                phase: 3,
                says: &[
                    "Credits of every account with their last day, so that the ones that expire first are used first.",
                ],
                parts: &[Part::Table {
                    title: "Credits",
                    columns: &["Account", "Credit", "Left", "Expires", "Used for"],
                }],
            }),
        },
        Page {
            id: "reports",
            title: "Reports",
            question: "Where did the time and the money go?",
            state: State::Planned(Plan {
                phase: 3,
                says: &[
                    "Cost and hours by project, account, machine and person, over any time, and what each job really used of its machine.",
                ],
                parts: &[
                    Part::Table {
                        title: "By project",
                        columns: &["Project", "Servers", "Hours", "Cost", "Against last month"],
                    },
                    Part::Table {
                        title: "What jobs used",
                        columns: &[
                            "Job",
                            "Cores used",
                            "Memory used",
                            "GPU used",
                            "A cheaper machine",
                        ],
                    },
                ],
            }),
        },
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
        Page {
            id: "types",
            title: "Machine types",
            question: "Which machines can I rent, and at what price?",
            state: State::Planned(Plan {
                phase: 1,
                says: &[
                    "Every machine of every account in one list, with its price. Search by cores, memory, GPU, price and region.",
                ],
                parts: &[Part::Table {
                    title: "Machine types",
                    columns: &[
                        "Type",
                        "Provider",
                        "Cores",
                        "Memory",
                        "GPU",
                        "On demand",
                        "Spot",
                    ],
                }],
            }),
        },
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
