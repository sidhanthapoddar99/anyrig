# The engine

Details of the crates in this folder, beside the rules of the root brief.

## What is kept without a server (`storage/`)

- The price of a kept thing comes in at one place, `Keeping::price` in `storage/src/thing.rs`. Every plan, cap and list goes by what it gives. A price that nobody knows, and a price of 0, refuse the making, because no cap could count what is kept.
- A size that cannot be read never becomes 0. The last known one goes on counting, and a new thing counts as the most it can be. What a copy can still add counts from before its first file until the copy is closed, also when its program was killed.
- Files go with a bucket only by a rule that `Files` in `storage/src/delete.rs` names. A person agrees to the files that they saw, so one that was changed later stays. At the date of a bucket for saves only the files go that this computer copied there and that nobody has changed since. Any other file stays, is named, and keeps the bucket, which goes on costing money.
- The provider's own rule on a bucket for saves deletes by the age of a file and knows nobody's name. So the plan says that it can delete a file whoever put it there.
- A bucket is asked for by its name, and somebody else can take that name once it is gone. So one that the account's list does not show with anyrig's tag is never asked to be deleted.
- Whether a bucket is closed to others is asked before every copy, because a person can open it at any moment.
- An address for an upload is bound to the size and the hash where the provider can hold it to them (`held_link`). Everywhere else, and for a file in pieces, the server reads the file out of the bucket once more and compares its hash with what it had said. What does not match is not called copied. That is still the word of that server, so `KnownFile::by` lets it count only for copies from the same one.
- An own server and a session at Colab have no snapshot and no image, and no container runs there. `can_keep_disk` and `Host::can_hold_containers` refuse before anybody is asked.
- A copy with a bucket goes both ways on every kind of machine: over `ssh` on a rented and on an own server, and over the link on a session at Colab. It needs no login there, and only the folder that this very copy made is ever deleted. A path without `/` or `~` in front begins where the one of a pull begins (`Carrier::place`).
- Files of a bucket that go to a stranger's machine ask the same question as a push, once for each bucket (`before_copy_of_bucket`), or a bucket would be a way around it.
- anyrig puts no `.env` file into a bucket and takes none out, by the rule in `access/src/copy/names.rs`, and a recipe is sent by the same rule. A login for a registry lies only in the memory of the server, in `/run/`, which no copy of a disk holds.

## How busy a server is (`usage/`)

- A look at the use goes over ssh, to a rented server with its proof and a proved end. It rides on the service's own look, or on a command there after 10 seconds and then each minute. An own server is looked at only while a command runs there or when a person asks, and it counts in no cost.
- Looks and the samples of a run (`exec --sample`) share one script and one parser, `access/src/counters/`, and `usage/src/seen.rs` makes one line of time of both, so no moment counts twice. Nobody looks at a server while samples come from it.
- Looks stay 30 days, and samples 30 days after the end of their run. The hours of a server and the sum of a run are written down before that and stay for ever. `usage/src/thin.rs` does it, once a day at most.
- Advice counts as certain only with a sample for every second of the run. Looks once a minute miss a peak, so from them alone it never says that a smaller machine is enough.
- A copy between a server and a bucket is work of that server, as a push or a pull is, although it has no record of its own.
