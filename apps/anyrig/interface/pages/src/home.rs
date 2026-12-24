//! The first page, and what is about anyrig itself.

use crate::{Page, Part, Plan, Section, State, ready, row};

pub(crate) const OVERVIEW: Section = Section {
    id: "overview",
    title: "Overview",
    group: "",
    key: '1',
    pages: &[ready(
        "now",
        "Overview",
        "What runs, what does it cost, and what needs me?",
    )],
};

pub(crate) const SETTINGS: Section = Section {
    id: "settings",
    title: "Settings",
    group: "anyrig",
    key: '0',
    pages: &[
        ready("general", "General", "How should anyrig look and behave?"),
        ready(
            "limits",
            "Defaults and caps",
            "What does a new server get, and what may it cost at most?",
        ),
        ready(
            "in-force",
            "In force",
            "Which value counts now, and where does it come from?",
        ),
        Page {
            id: "project",
            title: "Project file",
            question: "What does this project allow?",
            state: State::Planned(Plan {
                phase: 1,
                says: &[
                    "A project keeps an anyrig.toml in its root. It says which providers the project allows and what it may spend.",
                    "It can only narrow your own settings, never widen them, because any clone can hold one.",
                ],
                parts: &[Part::Settings {
                    title: "What the file can hold",
                    rows: &[
                        row("Providers", "The ones this project may use", &["none"]),
                        row("Region", "Where its servers start", &["the account's"]),
                        row(
                            "Dollars a day",
                            "The lower of this and your own cap counts",
                            &["your cap"],
                        ),
                        row(
                            "Longest hours",
                            "The lower of this and your own cap counts",
                            &["your cap"],
                        ),
                        row(
                            "Pools",
                            "Needs by name: cores, memory, GPU. Never a machine",
                            &["none"],
                        ),
                        row(
                            "Labels",
                            "They go on every server the project starts",
                            &["none"],
                        ),
                    ],
                }],
            }),
        },
        Page {
            id: "notifications",
            title: "Notifications",
            question: "When should anyrig tell me something?",
            state: State::Planned(Plan {
                phase: 4,
                says: &[
                    "anyrig will tell you before a cap is reached, when a server stands idle, and when an end did not go as planned.",
                ],
                parts: &[Part::Settings {
                    title: "Tell me",
                    rows: &[
                        row(
                            "Before a cap is reached",
                            "At a share of the cap that you choose",
                            &["80%"],
                        ),
                        row(
                            "When a server is idle",
                            "After a time that you choose",
                            &["on"],
                        ),
                        row(
                            "When an end fails",
                            "It cannot be turned off, because the server may still cost money",
                            &["always"],
                        ),
                    ],
                }],
            }),
        },
    ],
};

pub(crate) const HEALTH: Section = Section {
    id: "health",
    title: "Health",
    group: "anyrig",
    key: 'H',
    pages: &[
        ready(
            "problems",
            "Problems",
            "What is wrong, and how do I fix it?",
        ),
        Page {
            id: "service",
            title: "Background service",
            question: "Is anyrig watching while no terminal is open?",
            state: State::Planned(Plan {
                phase: 1,
                says: &[
                    "A small service will watch your servers and finish clean-ups while no terminal is open.",
                    "A server's own end never depends on it: each server ends itself.",
                ],
                parts: &[Part::Table {
                    title: "What it works on",
                    columns: &["Work", "Last done", "Next", "Result"],
                }],
            }),
        },
        Page {
            id: "checks",
            title: "Records check",
            question: "Do my records match what the providers say?",
            state: State::Planned(Plan {
                phase: 4,
                says: &[
                    "anyrig will ask each provider for everything the account holds and compare it with its own records. What is left over shows here, with what it costs.",
                ],
                parts: &[Part::Table {
                    title: "Differences",
                    columns: &[
                        "Account",
                        "What",
                        "In the records",
                        "At the provider",
                        "Costs per day",
                    ],
                }],
            }),
        },
        Page {
            id: "backups",
            title: "Backups",
            question: "Can I get my records back?",
            state: State::Planned(Plan {
                phase: 4,
                says: &[
                    "Copies of the database, made on a schedule and before every change of its shape, and a way to put one back.",
                ],
                parts: &[Part::Table {
                    title: "Copies",
                    columns: &["Made", "Reason", "Size", "Checked"],
                }],
            }),
        },
    ],
};

pub(crate) const HELP: Section = Section {
    id: "help",
    title: "Help",
    group: "anyrig",
    key: '?',
    pages: &[ready("help", "Help", "How does this work?")],
};
