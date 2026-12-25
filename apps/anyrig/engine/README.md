# The engine

Rules for single crates in this folder, beside those of the root brief. What holds for all of them, and everything that keeps a server from running on without an end, stands there.

## How busy a server is

- A run whose end nobody saw is not summed up, because its cost would be invented.
- A look at the use goes over ssh, to a rented server with its proof and a proved end. It rides on the service's own look, or on a command there after 10 seconds and then each minute. A server behind a link is never looked at, because each contact keeps it awake. An own server is, only while a command runs there or when a person asks, and it counts in no cost.
- Looks and the samples of a run (`exec --sample`) share one script and one parser, `engine/access/src/counters/`, and `engine/usage/src/seen.rs` makes one line of time of both, so no moment counts twice. Nobody looks at a server while samples come from it.
- Looks stay 30 days, and samples 30 days after the end of their run. The hours of a server and the sum of a run are written down before that and stay for ever. `thin.rs` does it, once a day at most.
- Advice counts as certain only with a sample for every second of the run. Looks once a minute miss a peak, so from them alone it never says that a smaller machine is enough.
- A report about money takes the idle time from here, through one function, `hours_seen`. `money/` stands below this crate and cannot use it, so each face hands that function in where it asks for a report, and all of them hand in the same one. `money/src/report/idle.rs` cuts the hours to the time of a row and adds them up, and knows no rule of its own about what idle means.
- The hours of the past are kept as one sum each. Where the edge of a day cuts one, a report counts only what cannot lie on the other side of it.
- What an idle server costs is a part of what it costs anyway. Where the account pays in units it is said in units and never in dollars alone, because nobody saves dollars there.
- Every word about a home that is no problem, such as an idle server or a credit that expires, is a `Notice` of `inventory/`. The crates that know such things build on that one, so the program hands their functions in, in one list.

## Choosing a machine

- The credit that is lost soonest comes first, then the lowest expected cost, then the names, so the same facts always give the same machine. One number holds all of the cost: the person's own rate for a unit, the least charge of a start, disk and traffic. A free place in a reservation is paid for already and costs nothing more.
- A quota that is full, a cap without room, a limit of the provider and a price that nobody knows each take a machine out of the choice, with the reason. The fullness of a quota is asked anew before it does so, because an old answer would hide a machine that is free.
- An account whose machines belong to strangers (`is_strangers_machine`) and one that lends sessions instead of servers are passed over until the person names the account or the project's file lists it. The answer says so and how to allow it.
- An account that gave no answer is named in the choice, and an old list can be looked at and never chosen from, because a choice must not look complete when it is not.
- The person's own servers stand beside a choice, at the person's own price or with none. anyrig cannot start one, and nobody looked whether it is busy.
- Announced traffic counts whole from the first moment, because nobody can read what was sent, and too high is safer than too low.
- `up` and `run` settle what an earlier program left halfway before they choose, because its money still counts against the caps. A screen's quote changes nothing, so it names those servers when a cap refuses.

## What bills on

- What bills on after a server's own end counts at its own price, `after_end_per_hour` in the record. Where nobody knows that price, all of the time counts in full, because too high is safer than too low.

## Commands and copies

- `anyrig exec` ends with the command's own code and prints nothing of anyrig between the command's lines, because scripts build on both. In place of its own codes 1 and 2 it uses 125, because nearly every program ends with those two. A broken connection has a code of its own.
- A copy is whole or it is not there. A push goes into a staging folder beside its target and counts only when its own last entry came with it, because some `tar` programs take a stream that was cut. What a push needs to know later lies in `.<name>.anyrig` beside the target. Only what the list in there names is ever removed on a server.

## Tests

- The tests answer ssh for the fake's servers with the system's `/usr/sbin/sshd`, as the same user and with a config of their own. They fail with one sentence where it is missing. `engine/access/` runs its tests for both kinds of server. No test reads `~/.ssh` or asks a person's agent.
- A program for tests starts no background service, unless `ANYRIG_TEST_TETHER` names a file that the test keeps locked. The service ends itself the moment that lock is free, also when the test was killed, so no test can leave one behind. `Computer::watched()` in `interface/cli/tests/program/` holds such a tether.
