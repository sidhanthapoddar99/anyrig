//! Accounts, other computers, and other programs.

use crate::{Page, Part, Plan, Row, Section, State, ready, row};

pub(crate) const ACCOUNTS: Section = Section {
    id: "accounts",
    title: "Accounts",
    group: "Connect",
    key: '7',
    pages: &[
        ready("cloud", "Cloud accounts", "Which accounts can anyrig use?"),
        ready(
            "own-servers",
            "Own servers",
            "Which of my own machines can take work?",
        ),
        Page {
            id: "keys",
            title: "Keys",
            question: "Which key opens which server?",
            state: State::Planned(Plan {
                phase: 1,
                says: &[
                    "One key for each server, made by anyrig and kept in its own folder. Your own ssh settings are never changed.",
                    "A key is deleted only when the provider confirms that its server is gone.",
                ],
                parts: &[Part::Table {
                    title: "Keys",
                    columns: &["Server", "Account", "Made", "Host checked", "State"],
                }],
            }),
        },
    ],
};

const PERMISSIONS: &[Row] = &[
    row(
        "Compute",
        "Run work and open a shell on this computer",
        &["off", "off"],
    ),
    row(
        "Use running servers",
        "Reach a server that already runs",
        &["off", "off"],
    ),
    row(
        "Start new servers",
        "Start, extend and end their own servers with this computer's account",
        &["off", "off"],
    ),
    row(
        "Get logins",
        "Receive the login itself. Never passed on",
        &["off", "never"],
    ),
    row(
        "Update logins",
        "Replace a login held here, without reading the old one",
        &["off", "never"],
    ),
];

pub(crate) const NODES: Section = Section {
    id: "nodes",
    title: "Nodes",
    group: "Connect",
    key: '8',
    pages: &[
        ready(
            "this-computer",
            "This computer",
            "Who is this computer to the others?",
        ),
        Page {
            id: "connected",
            title: "Connected nodes",
            question: "Which computers are connected, and what do we share?",
            state: State::Planned(Plan {
                phase: 6,
                says: &[
                    "Computers that run anyrig connect to each other and share their power, their accounts and their servers.",
                    "A node is known by its key and never by its address. A new connection shares nothing until you say so.",
                ],
                parts: &[
                    Part::Table {
                        title: "Nodes",
                        columns: &[
                            "Node",
                            "Online",
                            "I give",
                            "It gives",
                            "Reached by",
                            "Version",
                        ],
                    },
                    Part::Points {
                        title: "How two nodes connect",
                        points: &[
                            "One side makes an invitation. It works once, for a short time",
                            "The other side enters it, and both screens show the same short code",
                            "Both people confirm the code, and each side names the other",
                        ],
                    },
                ],
            }),
        },
        Page {
            id: "nearby",
            title: "Nearby",
            question: "Which nodes are on this network?",
            state: State::Planned(Plan {
                phase: 6,
                says: &[
                    "Nodes that anyrig finds on the local network. Finding one connects nothing: you still connect it by hand.",
                ],
                parts: &[Part::Table {
                    title: "Found here",
                    columns: &["Node", "Address", "Version", "Connected"],
                }],
            }),
        },
        Page {
            id: "sharing",
            title: "What I share",
            question: "What may each node do with my own things?",
            state: State::Planned(Plan {
                phase: 6,
                says: &[
                    "Each connection has its own page. Direct is for the node at the other end. Indirect is for the nodes behind it, and needs direct.",
                    "Accounts and servers are shared one by one, each with its own caps.",
                ],
                parts: &[
                    Part::Switches {
                        title: "For each connection",
                        columns: &["Direct", "Indirect"],
                        rows: PERMISSIONS,
                    },
                    Part::Settings {
                        title: "Limits for each connection",
                        rows: &[
                            row(
                                "Dollars a day",
                                "The most it may spend with my accounts",
                                &["you choose"],
                            ),
                            row(
                                "Longest hours",
                                "The latest end one of its servers may have",
                                &["your cap"],
                            ),
                            row("Servers at once", "How many it may run", &["you choose"]),
                            row(
                                "Regions and types",
                                "Which ones it may start",
                                &["you choose"],
                            ),
                        ],
                    },
                ],
            }),
        },
        Page {
            id: "passing-on",
            title: "What I pass on",
            question: "What may a node do with things that others gave me?",
            state: State::Planned(Plan {
                phase: 6,
                says: &[
                    "What one node gave you, you can let another one use, when the owner allows it. Every node on the way must agree, and one refusal ends it.",
                    "A switch that the owner does not allow is locked, and says why.",
                ],
                parts: &[Part::Switches {
                    title: "For each connection and each owner",
                    columns: &["Direct", "Indirect"],
                    rows: PERMISSIONS,
                }],
            }),
        },
        Page {
            id: "guests",
            title: "Guests",
            question: "Who works on this computer, and within what limits?",
            state: State::Planned(Plan {
                phase: 6,
                says: &[
                    "Work of another node is locked into one folder of its own. It cannot see your files, your logins or your network.",
                ],
                parts: &[
                    Part::Table {
                        title: "Guest work",
                        columns: &["Node", "Work", "Cores", "Memory", "Disk", "Since"],
                    },
                    Part::Switches {
                        title: "For each connection",
                        columns: &["Direct", "Indirect"],
                        rows: &[row(
                            "Sandbox",
                            "Lock its work into a folder of its own",
                            &["on", "on"],
                        )],
                    },
                    Part::Settings {
                        title: "Limits for guests",
                        rows: &[
                            row("Cores", "The most all guests use together", &["you choose"]),
                            row(
                                "Memory",
                                "The most all guests use together",
                                &["you choose"],
                            ),
                            row(
                                "Disk",
                                "The most a guest's folder may hold",
                                &["you choose"],
                            ),
                            row(
                                "Time",
                                "The longest one piece of work may run",
                                &["you choose"],
                            ),
                            row("Jobs at once", "How many may run together", &["you choose"]),
                            row("GPU", "Whether guests may use it", &["no"]),
                        ],
                    },
                ],
            }),
        },
        Page {
            id: "network",
            title: "Network settings",
            question: "May this computer take part at all?",
            state: State::Planned(Plan {
                phase: 6,
                says: &[
                    "The main switches, once for this computer. Off here means off for every connection.",
                ],
                parts: &[
                    Part::Settings {
                        title: "The network",
                        rows: &[
                            row("Connect to other nodes", "The whole feature", &["off"]),
                            row(
                                "Accept connections",
                                "Listen on an address and a port of this computer",
                                &["off"],
                            ),
                            row(
                                "Find nodes nearby",
                                "Show nodes on the local network",
                                &["off"],
                            ),
                        ],
                    },
                    Part::Switches {
                        title: "Main switches",
                        columns: &["My own", "Passed on"],
                        rows: &[
                            row(
                                "Compute",
                                "Off stops it for every connection",
                                &["on", "on"],
                            ),
                            row(
                                "Use running servers",
                                "Off stops it for every connection",
                                &["on", "on"],
                            ),
                            row(
                                "Start new servers",
                                "Off stops it for every connection",
                                &["on", "on"],
                            ),
                            row(
                                "Get logins",
                                "Off stops it for every connection",
                                &["off", "never"],
                            ),
                            row(
                                "Update logins",
                                "Off stops it for every connection",
                                &["off", "never"],
                            ),
                        ],
                    },
                ],
            }),
        },
    ],
};

pub(crate) const INTEGRATIONS: Section = Section {
    id: "integrations",
    title: "Integrations",
    group: "Connect",
    key: '9',
    pages: &[
        Page {
            id: "clients",
            title: "Clients",
            question: "Which programs use anyrig, and how much?",
            state: State::Planned(Plan {
                phase: 5,
                says: &[
                    "A program such as fastgate hands anyrig a job and gets the result back. Each one is a client with its own name, limits and records.",
                ],
                parts: &[
                    Part::Table {
                        title: "Clients",
                        columns: &["Client", "Last seen", "Servers", "Spent this month", "Cap"],
                    },
                    Part::Settings {
                        title: "Limits for each client",
                        rows: &[
                            row("Dollars a day", "Under your own cap", &["you choose"]),
                            row("Servers at once", "How many it may run", &["you choose"]),
                            row("Accounts", "Which ones it may use", &["none"]),
                        ],
                    },
                ],
            }),
        },
        Page {
            id: "shared-machines",
            title: "Shared machines",
            question: "Who holds which machine?",
            state: State::Planned(Plan {
                phase: 5,
                says: &[
                    "A machine that is still up can take the next job before a new one starts. A hold says who uses it, and an idle machine ends by itself.",
                ],
                parts: &[Part::Table {
                    title: "Holds",
                    columns: &["Machine", "Held by", "Since", "Idle for", "Ends"],
                }],
            }),
        },
        Page {
            id: "ai-agents",
            title: "AI agents",
            question: "What may an AI do with my machines?",
            state: State::Planned(Plan {
                phase: 5,
                says: &[
                    "An AI app connects over MCP and uses machines inside limits that you set. It has a name, permissions and records, as any client has.",
                ],
                parts: &[
                    Part::Table {
                        title: "Agents",
                        columns: &["Agent", "Last seen", "May start", "Last 24 hours", "Cap"],
                    },
                    Part::Settings {
                        title: "Limits for each agent",
                        rows: &[
                            row("May look", "See servers, runs and cost", &["you choose"]),
                            row("May run", "Run commands on servers you name", &["off"]),
                            row("May start", "Start servers under a cap", &["off"]),
                        ],
                    },
                ],
            }),
        },
        Page {
            id: "events",
            title: "Events",
            question: "What can other programs listen to?",
            state: State::Planned(Plan {
                phase: 5,
                says: &[
                    "A stream of what happens: a server started, a job ended, a cap came near. Programs follow it instead of asking again and again.",
                ],
                parts: &[Part::Table {
                    title: "Events",
                    columns: &["Time", "What", "Server", "Client"],
                }],
            }),
        },
    ],
};
