# The engine

Rules for single crates in this folder, beside those of the root brief. What holds for all of them, and everything that keeps a server from running on without an end, stands there. Every path here begins in this folder.

## What is kept without a server (`storage/`)

- The price of whatever lasts comes in at one place, `list_price` in `storage/src/thing.rs`. `Keeping::price` asks there for a bucket, a snapshot or an image, and the list of what still bills asks there also for a disk and an address that no server holds. Every plan, cap, list and report goes by what it gives, and `caps/src/kept.rs` alone makes an hour or a month of it, so one thing never has two prices. A price that nobody knows, and a price of 0, refuse the making, because no cap could count what is kept.
- A size that cannot be read never becomes 0. The last known one goes on counting, and a new thing counts as the most it can be. What a copy can still add counts from before its first file until the copy is closed, also when its program was killed.
- Files go with a bucket only by a rule that `Files` in `storage/src/delete.rs` names. A person agrees to the files that they saw, so one that was changed later stays. At the date of a bucket for saves only the files go that this computer copied there and that nobody has changed since. Any other file stays, is named, and keeps the bucket, which goes on costing money.
- The provider's own rule on a bucket for saves deletes by the age of a file and knows nobody's name. So every save of anyrig lies below `SAVES` (`anyrig/saves/`), the rule names only that place, and a copy of a person into it is refused. The rule is read back with its place after it was written, and once more at each full look (`storage/src/date.rs`). A wider one that anyrig made is corrected there. A rule of a person's stays as it is, and is named where it deletes saves too early.
- A file is read back only by the server that sent it, or held to its hash by the provider. This computer never reads one out of the bucket to compare it. That is a known limit: `KnownFile::by` says whose word it is.
- A bucket is asked for by its name, and somebody else can take that name once it is gone. So one that the account's list does not show with anyrig's tag is never asked to be deleted.
- Whether a bucket is closed to others is asked before every copy, because a person can open it at any moment.
- An address for an upload is bound to the size and the hash where the provider can hold it to them (`held_link`). Everywhere else, and for a file in pieces, the server reads the file out of the bucket once more and compares its hash with what it had said. What does not match is not called copied. That is still the word of that server, so `KnownFile::by` lets it count only for copies from the same one.
- An own server and a session at Colab have no snapshot and no image, and no container runs there. `can_keep_disk` and `Host::can_hold_containers` refuse before anybody is asked.
- A copy with a bucket goes both ways on every kind of machine: over `ssh` on a rented and on an own server, and over the link on a session at Colab. It needs no login there, and only the folder that this very copy made is ever deleted. A path without `/` or `~` in front begins where the one of a pull begins (`Carrier::place`).
- Files of a bucket that go to a stranger's machine ask the same question as a push, once for each bucket (`before_copy_of_bucket`), or a bucket would be a way around it.
- anyrig puts no `.env` file into a bucket and takes none out, by the rule in `access/src/copy/names.rs`, and a recipe is sent by the same rule. A login for a registry lies only in the memory of the server, in `/run/`, which no copy of a disk holds.

- What leaves a bucket, and what a server sends to one, costs what `traffic_price` says, or what the server's own offer said. It is worked out from the size, counts against the caps before the first file goes, and stays with a copy that was killed. In one region of one provider it is free, and so is what this computer or an own server sends. Where nobody knows the price, the copy says so and no cap counts it, because it goes by what a provider does not tell.
- The copies of a server take from the traffic that was announced with its start first. Only what goes beyond it is new money (`Beside::copied_beyond`), beside the reservation and never in it, so an extension adds it once.

## Work that goes on alone (`jobs/`)

- Two things run a command to its end. `anyrig run` (`actions/src/oneshot/`) starts a server, waits for the command and ends the server, so it needs this computer from the first moment to the last. A background job (`jobs start`, `exec --background`) goes on while this computer is off. Both start through `actions/src/start/`, copy through `access/src/copy/` and end through `lifecycle/`. The words of both name the other one, because a person who takes the wrong one loses work or pays for a server that waits.
- Whether a command has ended with all its processes is asked in one place, `access/src/script/left.rs`. It says that nothing is left only after three empty looks in a row, because a program that starts another one and ends can slip through one look. A program that left the session and wrote over its own variables is found by nobody.
- `jobs start` holds the lock of `anyrig run` until the job is written down. So recovery ends a server whose program died before that.
- A job closes last: after the end of a server that is to end with it, and after its saves are deleted, because nobody looks at a closed job again. Saves are deleted only once their server can send no more of them.
- What saves the work (`access/src/save/save.sh`) begins in the shell that stays beside the job (`access/src/background/launch.sh`), and never in the script that begins the job, because that one gives up on a busy server. Its pauses count from times that are written down: when the job began, and when the last save was noted.
- No login goes to a server for its saves. It gets signed addresses, each for one object, as files for `curl -K`, because every program there can read the words of a command. An address stands in no record, log or message. Only the bucket's own list says that there is no save, because a refused address can mean either. `.ssh` and `.anyrig` are in no save, because they belong to one server.
- What a job may still save counts against the caps before its server gets the first address, and until the job is closed. Everything of a job in a bucket lies below `SAVES` and its own ID, and `storage/src/saves.rs` alone lists, addresses and deletes it.
- The code of a job whose server is gone comes from the object `ended` in its bucket. Without that nobody knows it, and the job is lost or has an unknown code, never the code 0.
- After three starts in a row on which the job did not begin, no other one is tried, and the job says so. A start for which nobody has an answer is not one of them, because its server may still come. The next one then waits until that server's asked end is over, so there are never two.
- A job on a server that lives by its contact, such as a session at Colab, is refused, because it would end with the terminal. On an own server a job runs, but it has no end and no next server.
- The words of a job's command go to its server through standard input, because every program there and here can read the words of `ssh`.
- What the saves and results of a job cost on their way out of its server is one row per server and job (`saves_sent`), written by `jobs/src/sending.rs` alone. All that can still follow until the server's end counts from the start, and each look lowers it to what the server says. A cap is asked only when the row grows. An extension adds what the saves can cost in that time (`SavesCost::grows_by`) and asks the caps for it, because nobody can stop them from far away once the server knows its new end.
- Reading a save back for the next server is traffic of the bucket and counts there. It is asked for before that server is paid for.
- The next server of a job is chosen by the same `choose` as the first one, inside the `Frame` that the person agreed to: their need or type, their region, and the logins of that moment. A login that was added later is not in it. Its place is written down before anybody is asked for it. While a server may be open for it, exactly the same is asked for again, whatever would be chosen by now.
- A place that gave no server is left out of the next choice (`Again.not_there`) until nothing else is left, or the job begins.
- `watch/src/jobs.rs` looks at the jobs after the servers, so an end that is due always goes before the next start.

## Fleets, pools and served models (`fleets/`)

- They go on by looks. Each one stands under a lock of its own and is safe to repeat after a kill at any step. The service looks (`watch/src/fleets.rs`), and so does a command that waits. A page only writes down what somebody asked for.
- Every server comes through `start_group` of `actions/`, with the limit that it shares as one more thing that the start has to fit into. `caps/src/shared.rs` adds that limit up by the sum of every other cap, so it holds copies, a least price and what goes on after an end.
- The first servers of a fleet are asked for once. After a crash the ones that are there count, and no others are asked for. A server is lost only when its provider says that it is gone, before its time, and nobody asked for its end: `ends_asked` notes that before the provider is asked. One that does not answer is not lost, because a new one beside it would be paid twice.
- A lost server is replaced only with `--replace`, one in a look, chosen anew inside the frame, and not in the last hour. A cap that has no room is no failed start. After three failed starts in a row, for a fleet as for a pool, no other one is tried and it says so.
- Each piece of the work of a fleet is one job of `jobs/`, so all its rules hold: a piece begins at most once on a server. One that was lost is named, and it runs again only with `--repeat-lost`.
- A server ends once no work is left for it. One whose results could not come here stays until the end of the fleet, and every screen says so. A person may extend one server past that end, and the fleet stays open for it.
- A pool has an end of its own, always. Its servers wait on purpose, so they are never called idle: what waiting costs is counted apart (`inventory/src/waiting.rs`), and the advice names the pool. A server that is handed out leaves the pool's group and is held to the caps of the project that took it. It has answered over ssh just before.
- A model is a job too. It ends with its server when it did not answer in time, when it never began, when it ended four times, when its port was open to others, or when nobody asked it anything for the time that a person named. Without its numbers nobody can tell that it is quiet, so it then stays until its own end and says why.
- One program holds the way to a model, under a lock, and it keeps its port here also after the connection broke. A service that is killed can leave its `ssh` behind until the server ends.
- An own server and a session at Colab belong to none of the three. A stranger's machine does only where its account is named.

## Spot servers

- `lifecycle/src/taken.rs` is the one place that decides how a server went. Only a provider's own word makes it "taken back". One that is gone before its end for no known reason "went early", and gets no next server.
- A Spot server that is gone counts against the caps with its price on demand until its real cost is known. Nothing here learns that yet, so today it stays that way.
- `--capacity any` is one request with both kinds, each held to its own quota. After two servers in a row that were taken back, a job that said `any` asks on demand.

## How busy a server is (`usage/`)

- A run whose end nobody saw is not summed up, because its cost would be invented.
- A look at the use goes over ssh, to a rented server with its proof and a proved end. It rides on the service's own look, or on a command there after 10 seconds and then each minute. A server behind a link is never looked at, because each contact keeps it awake. An own server is, only while a command runs there or when a person asks, and it counts in no cost.
- Looks and the samples of a run (`exec --sample`) share one script and one parser, `access/src/counters/`, and `usage/src/seen.rs` makes one line of time of both, so no moment counts twice. Nobody looks at a server while samples come from it.
- Looks stay 30 days, and samples 30 days after the end of their run. The hours of a server and the sum of a run are written down before that and stay for ever. `usage/src/thin.rs` does it, once a day at most.
- Advice counts as certain only with a sample for every second of the run. Looks once a minute miss a peak, so from them alone it never says that a smaller machine is enough.
- A report about money takes the idle time from here, through one function, `hours_seen`. `money/` stands below this crate and cannot use it, so each face hands that function in where it asks for a report, and all of them hand in the same one. `money/src/report/idle.rs` cuts the hours to the time of a row and adds them up, and knows no rule of its own about what idle means.
- The hours of the past are kept as one sum each. Where the edge of a day cuts one, a report counts only what cannot lie on the other side of it.
- What an idle server costs is a part of what it costs anyway. Where the account pays in units it is said in units and never in dollars alone, because nobody saves dollars there.
- Every word about a home that is no problem, such as an idle server or a credit that expires, is a `Notice` of `inventory/`. The crates that know such things build on that one, so the program hands their functions in, in one list.
- A copy between a server and a bucket is work of that server, as a push or a pull is, although it has no record of its own.

## The books (`money/`)

- What still bills is one list, `actions/src/money/still.rs`: what this computer keeps, by its records, and beside it what the accounts show and no record here covers. `anyrig cost --still-billing`, the pages and the total go by it. A disk of a server whose record is open is not in it, because that server counts at its full price until it is gone. A part of a kept thing, such as the snapshot below an image, is not in it either.
- A report counts a kept thing by the hours and the sizes in its record (`money/src/report.rs`), beside the servers. One without a known price makes a sum say "at least".
- In the comparison with a bill, a line goes to the server or the kept thing whose tag or ID it carries. A snapshot with the tag of a server is another thing and never goes to that server. Storage and traffic without a tag may be anyrig's or not, so they stand by themselves as "Not explained, no tag" (`not_told`) and in no other number.
- AWS puts a tag on a bill only after a person switched it on there, and kept things carry their own, `anyrig-kept`. While only the one of the servers is on, the comparison goes on for servers and says how to switch on the other.

## Choosing a machine

- The credit that is lost soonest comes first, then the lowest expected cost, then the names, so the same facts always give the same machine. One number holds all of the cost: the person's own rate for a unit, the least charge of a start, disk and traffic. A free place in a reservation is paid for already and costs nothing more.
- A quota that is full, a cap without room, a limit of the provider and a price that nobody knows each take a machine out of the choice, with the reason. The fullness of a quota is asked anew before it does so, because an old answer would hide a machine that is free.
- A Spot server is compared at its price of this moment and meets the caps at its price on demand (`Costs::expected` and `Costs::most`), and the sentence says both, that it can be taken back, and which provider gives no warning. Without a price of this moment it stands behind every machine that has one, also behind one that a credit pays. With `--capacity any` the start turns to one on demand only where that is the best one on demand too (`Choice::falls_back`), because a person agreed to one place.
- What the saves of a job can send is in the number of each place (`Job::sends`), because it costs nothing where the bucket lies and can cost more than the server everywhere else.
- An account whose machines belong to strangers (`is_strangers_machine`) and one that lends sessions instead of servers are passed over until the person names the account or the project's file lists it. The answer says so and how to allow it.
- An account that gave no answer is named in the choice, and an old list can be looked at and never chosen from, because a choice must not look complete when it is not.
- The person's own servers stand beside a choice, at the person's own price or with none. anyrig cannot start one, and nobody looked whether it is busy.
- An image or a snapshot lies in one region of one account, runs on one processor and needs a disk of its size. So `choose/source.rs` leaves only those places, names every other account with that reason, and takes each price with that disk (`offers_with_disk`). The start asks for the price with the same disk, so what is compared, agreed to and set aside is one number.
- The image of a project's file counts in every choice there, and the quote writes its ID into the form. A form without it is refused at the start, because a newer image could have another disk and another price.
- Announced traffic counts whole from the first moment, because nobody can read what was sent, and too high is safer than too low.
- `up` and `run` settle what an earlier program left halfway before they choose, because its money still counts against the caps. A screen's quote changes nothing, so it names those servers when a cap refuses.

## What bills on

- What bills on after a server's own end counts at its own price, `after_end_per_hour` in the record. Where nobody knows that price, all of the time counts in full, because too high is safer than too low.

## Commands and copies

- `anyrig exec` ends with the command's own code and prints nothing of anyrig between the command's lines, because scripts build on both. In place of its own codes 1 and 2 it uses 125, because nearly every program ends with those two. A broken connection has a code of its own.
- A copy is whole or it is not there. A push goes into a staging folder beside its target and counts only when its own last entry came with it, because some `tar` programs take a stream that was cut. What a push needs to know later lies in `.<name>.anyrig` beside the target. Only what the list in there names is ever removed on a server.

## Tests

- The tests answer ssh for the fake's servers with the system's `/usr/sbin/sshd`, as the same user and with a config of their own. They fail with one sentence where it is missing. `access/` runs its tests for both kinds of server. No test reads `~/.ssh` or asks a person's agent.
- A program for tests starts no background service, unless `ANYRIG_TEST_TETHER` names a file that the test keeps locked. The service ends itself the moment that lock is free, also when the test was killed, so no test can leave one behind. `Computer::watched()` in `../interface/cli/tests/program/` holds such a tether.
