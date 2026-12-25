//! Servers, what runs on them, and what is kept for them.

use crate::{Page, Part, Plan, Section, State, ready};

pub(crate) const SERVERS: Section = Section {
    id: "servers",
    title: "Servers",
    group: "Work",
    key: '2',
    pages: &[
        ready(
            "running",
            "Running",
            "What runs, what does it cost, and when does it end?",
        ),
        ready("past", "Past", "What ran before, and what did it cost?"),
        ready(
            "start",
            "Start a server",
            "Which machine, at what price, until when?",
        ),
        ready(
            "all",
            "On the accounts",
            "What costs money there, whoever started it?",
        ),
        ready("groups", "Groups", "Which servers belong together?"),
        ready("use", "Use", "Which servers do nothing?"),
        ready("fleets", "Fleets", "How do many servers work as one?"),
        ready("pools", "Pools", "Which servers wait for work?"),
        ready("models", "Served models", "Which models answer now?"),
    ],
};

pub(crate) const RUNS: Section = Section {
    id: "runs",
    title: "Runs",
    group: "Work",
    key: '3',
    pages: &[
        ready(
            "commands",
            "Commands",
            "What ran on the servers, and how did it end?",
        ),
        ready("copies", "Copies", "Which files went where?"),
        ready(
            "jobs",
            "Background jobs",
            "What goes on without a terminal?",
        ),
        Page {
            id: "pipelines",
            title: "Pipelines",
            question: "How far is a whole job?",
            state: State::Planned(Plan {
                phase: 5,
                says: &[
                    "A pipeline is one job from start to finish: a machine, files in, a command, files out. Any program can hand one in, and it can be retried without paying twice.",
                ],
                parts: &[Part::Table {
                    title: "Pipelines",
                    columns: &[
                        "Pipeline",
                        "Client",
                        "Step",
                        "Machines",
                        "Cost so far",
                        "Result",
                    ],
                }],
            }),
        },
    ],
};

pub(crate) const STORAGE: Section = Section {
    id: "storage",
    title: "Storage",
    group: "Work",
    key: '4',
    pages: &[
        Page {
            id: "buckets",
            title: "Buckets",
            question: "What is kept at the providers?",
            state: State::Ready,
        },
        Page {
            id: "snapshots",
            title: "Snapshots",
            question: "Which disks can I bring back?",
            state: State::Ready,
        },
        Page {
            id: "images",
            title: "Machine images",
            question: "What can a server start from?",
            state: State::Ready,
        },
        Page {
            id: "registries",
            title: "Registries",
            question: "Where do my containers live?",
            state: State::Ready,
        },
        Page {
            id: "build-cache",
            title: "Build cache",
            question: "What do builds share?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "One place for the build results that several machines share, so that no machine builds the same thing twice.",
                ],
                parts: &[Part::Table {
                    title: "Caches",
                    columns: &["Cache", "Project", "Size", "Found", "Missed"],
                }],
            }),
        },
    ],
};
