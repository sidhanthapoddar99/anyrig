//! Servers, what runs on them, and what is kept for them.

use crate::{Page, Part, Plan, Section, State, ready, row};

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
        Page {
            id: "start",
            title: "Start a server",
            question: "Which machine, at what price, until when?",
            state: State::Planned(Plan {
                phase: 1,
                says: &[
                    "Choose a machine, see its price and what is left under your caps, then confirm.",
                    "Every server gets an end when it starts, and proves that it can end itself before you use it.",
                ],
                parts: &[
                    Part::Settings {
                        title: "The server",
                        rows: &[
                            row("Account", "Which account pays", &["your default"]),
                            row("Region", "Where it runs", &["the account's"]),
                            row(
                                "Machine type",
                                "Cores, memory and GPU, each with its price",
                                &["you choose"],
                            ),
                            row(
                                "Capacity",
                                "On demand. Spot is cheaper and can be taken away",
                                &["on demand"],
                            ),
                            row("Hours", "When it ends by itself", &["your default"]),
                            row("Name and project", "How you find it again", &["you choose"]),
                        ],
                    },
                    Part::Points {
                        title: "Shown before you confirm",
                        points: &[
                            "The price per hour, and the most it can cost until its end",
                            "What is left under your caps, for the last 24 hours and for this month",
                            "The exact time it ends",
                        ],
                    },
                ],
            }),
        },
        Page {
            id: "groups",
            title: "Groups",
            question: "Which servers belong together?",
            state: State::Planned(Plan {
                phase: 1,
                says: &[
                    "Servers that share a label are one group. You will see them, run a command on them and end them together.",
                ],
                parts: &[Part::Table {
                    title: "Groups",
                    columns: &["Label", "Servers", "Running", "Cost so far", "Ends"],
                }],
            }),
        },
        Page {
            id: "fleets",
            title: "Fleets",
            question: "How do many servers work as one?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "A fleet is a number of servers of one kind. anyrig starts them, spreads the work over them, replaces one that is lost, and ends them all.",
                ],
                parts: &[Part::Table {
                    title: "Fleets",
                    columns: &[
                        "Fleet",
                        "Wanted",
                        "Running",
                        "Work left",
                        "Cost so far",
                        "Ends",
                    ],
                }],
            }),
        },
        Page {
            id: "kept-ready",
            title: "Kept ready",
            question: "Which servers wait for work?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "Servers that are started ahead, so that work begins in seconds. Each one has an idle limit and an end of its own.",
                ],
                parts: &[Part::Table {
                    title: "Pools",
                    columns: &["Pool", "Ready", "In use", "Idle limit", "Cost per hour"],
                }],
            }),
        },
        Page {
            id: "models",
            title: "Served models",
            question: "Which models answer now?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "Keep a model running on a rented GPU, with its own address, its own end and its own cap.",
                ],
                parts: &[Part::Table {
                    title: "Models",
                    columns: &[
                        "Model",
                        "Server",
                        "Address",
                        "Requests",
                        "Cost so far",
                        "Ends",
                    ],
                }],
            }),
        },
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
        Page {
            id: "jobs",
            title: "Background jobs",
            question: "What goes on without a terminal?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "A job goes on when you close the laptop or lose the connection. Its output is kept, and you can come back to it at any time.",
                ],
                parts: &[Part::Table {
                    title: "Jobs",
                    columns: &["Job", "Server", "State", "Started", "Took", "Last line"],
                }],
            }),
        },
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
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "Data and results in S3, Cloud Storage and Blob, in one list. Copy between a bucket, a server and this computer.",
                ],
                parts: &[Part::Table {
                    title: "Buckets",
                    columns: &["Bucket", "Account", "Region", "Size", "Costs per month"],
                }],
            }),
        },
        Page {
            id: "snapshots",
            title: "Snapshots",
            question: "Which disks can I bring back?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "A copy of a server's disk. A new server starts from it with everything in place.",
                ],
                parts: &[Part::Table {
                    title: "Snapshots",
                    columns: &["Snapshot", "Of server", "Made", "Size", "Costs per month"],
                }],
            }),
        },
        Page {
            id: "images",
            title: "Machine images",
            question: "What can a server start from?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "Images with your tools and warm caches inside, so that work starts in seconds. Only images from your own list are ever used.",
                ],
                parts: &[Part::Table {
                    title: "Images",
                    columns: &["Image", "Account", "Region", "Made", "Used by"],
                }],
            }),
        },
        Page {
            id: "registries",
            title: "Registries",
            question: "Where do my containers live?",
            state: State::Planned(Plan {
                phase: 2,
                says: &[
                    "The container registries of your accounts, for jobs that run in a container.",
                ],
                parts: &[Part::Table {
                    title: "Registries",
                    columns: &["Registry", "Account", "Images", "Size"],
                }],
            }),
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
