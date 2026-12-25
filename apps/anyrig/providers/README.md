# The providers

Rules for the crates in this folder, beside those of the root brief. Those under a provider's name are about that one alone, and nothing outside this folder may depend on them.

## How many calls

- `shared/base/src/manners.rs` is the one way of holding calls back. An adapter asks it before each request that it really sends, also one that it sends again, and tells it when the provider refused one because there were too many. That empties the count and slows every program of the home down.
- anyrig plans with half of each limit that a provider publishes, because its console and other tools draw from the same one. The numbers stand as `Bucket` in the crate that sends: `aws/src/throttle.rs`, `azure/src/ask/call.rs`, `google-cloud/src/call.rs` and `vast-ai/src/call.rs`. Google and Vast.ai publish none, so theirs are low ones to begin with. Akash has none, and Google names none for Colab, so there only a refusal counts.
- `all/src/polite.rs` says what each question is for. Whoever only looks waits first, a start waits for some of the room, and what an end needs, or the proof of one, never waits, because a held-up end costs money. Every method of the contract has to be passed on there, because one with a default would be lost without a word. A test holds it to that.
- The request that starts a server goes out once, whatever the answer is, also when the login was refused, because only a person asks for a second start. What follows it, up to the proof of its end, counts as an end.
- A question about a bill goes out once where the provider charges for it (`price_of_asking`), because each try may cost what a person said yes to once. That price is the most it can cost. A provider without a bill or a balance answers `Unsupported` with what a person can do instead, and never with an empty list.

## What was billed

- A provider that takes a failed start back says with `Failure::has_run` whether something of it ran, because that time was billed although nothing is left.
- A line of a bill says which kind of thing it is for (`Part`) wherever the provider's words tell it. Where all storage stands under one word, as at Azure, a line without a tag is never given out as the disk of a server, because it can be anybody's bucket or snapshot.
- `aws/` asks for the bill with the tag of servers and with the one of kept things, `anyrig-kept`, in two questions, because one answer groups by two things at most. What is asked costs no more than `price_of_asking` says, also with both.
- A snapshot or an image that the provider gave up on is an answer with `has_failed`, and never "no answer", because it can bill until it is deleted.

## The rule by age on a bucket

- `delete_after` makes the provider delete what lies below one place of a bucket once it is so many days old. It reads the rules first and writes only what is not right yet, because it is asked for again and again.
- S3, Google Cloud Storage and Azure take all rules in one request that replaces the old ones. So the rules of a person go back with it as they came, and Google refuses the writing when somebody changed them in between. S3 and Azure cannot tell, so a rule that a person writes in that same moment can be lost there. A rule of a person's that deletes earlier is given back in `AgeRule::sooner` and never changed.
- It is read back after the writing. `is_shown` says whether the provider shows it already, because S3 can take some minutes.

## Addresses for an upload

- `held_link` gives an address that takes only the named size and hash. AWS can do it: both stand in the signed headers, and S3 refuses anything else.
- Google Cloud has signed headers too, but only a key of a service account can sign such an address. anyrig works with a person's login, which has none, and sends a small token that opens one object. So a plain address is used there.
- Azure signs headers only with an address of the version 2026-04-06, and checks what was sent only by MD5 or CRC64 and never by SHA-256. So a plain address is used there too.

## Spot

- No Spot server may cost more than its price on demand, because the caps count that one. AWS gets it as the most with the start, and Azure is asked for `maxPrice` -1, which means the same there. Google Cloud takes no such number. A bid at Vast.ai is the price for all of its rental.
- `notice_check` is a script that runs on the server itself, because no provider says it anywhere else in time. It ends with 0 and the time when one was announced, with 1 when none was, and with anything else when nobody can tell. AWS is asked every 5 seconds, Azure and Google Cloud every 10. A provider without one gives no warning, and the start says so before the yes.
- `why_gone` answers `TakenBack` only when the provider's own record says that. Everything else is `CannotTell`, because a next server for the job depends on it. Colab never says why.
- `stands_still_when_taken` is true for Vast.ai alone. An interruptible rental that was outbid is only paused, its disk bills on, and nothing on it can end it. So it starts only while the background service runs, which ends it at its next look.
- AWS gives no Spot price of this very moment: its list is kept for a day.

## What a refusal may say

- `contract/src/names.rs` takes account numbers, ARNs, project names, subscriptions, mail addresses and the names of buckets, also in an address, out of a refusal before it is kept or stands beside a price list, because it can be shown in a place that others see. Each crate has a test with the words of its own provider. The person's own name for the account stays.

## Quotas and reservations

- `Quota` names the types that it counts exactly as `offers` names them. Without a type it counts nothing that anyrig starts. A number that is no limit is left out, such as the 0 that Google shows for Spot until a project has a quota for it.
- `Reservation::gets` says whether a new server takes such a place. It is `Surely` only when the provider promises it to a server that names no reservation. AWS, Azure and Google Cloud choose the zone or tie it to one, so theirs are `Perhaps`, and `Never` when it has to be named or is for another system. A choice takes a free `Surely` before a cheaper type.
- `Reservation::holds_machines` says that the provider counts its machines as used already, so a server that gets one needs no more room in a quota.
- No code and no right in a policy buys, changes or gives back any of it.

## AWS

- `aws/` signs its own requests and sends them through `shared/http/`, because the official SDK makes the program five times as large and its first build twenty times as slow.
- `aws/policy.json` holds the rights that a login needs to start and end servers. A test fails when a call needs one more or one less. Each further part has a file of its own in `aws/policies/`, because a login should not be able to do what nobody uses.
- `aws/` never buys, never shares what is kept and never changes the account. A test reads its source for the names of such calls.
- `aws/` asks only buckets whose name anyrig made, because the name holds the record, the account and the region, and nobody else can take one like it.

## Google Cloud

- `google-cloud/` writes its own requests too, over `shared/http/`. It asks the program `gcloud` for the project and for a token, and reads no file of gcloud, because the shape of those is not documented. The token stays in memory, and a server only ever gets a smaller one. The feature `google-cloud` is off for the same reason as `aws`, and `role.json` holds the rights that a login needs there.
- On Google Cloud no server is created without `terminationTime` and the action `DELETE` in the same request, and never with `maxRunDuration`, because a stop and a new start would give the server its full time again. A stopped server counts as there: Google clears its end and bills its disk. Its proof also refuses a server of another kind than the one asked for or on an old disk, because a server whose answer was lost is checked nowhere else. A disk whose server never showed keeps the record open, because it bills until somebody deletes it.

## Azure

- `azure/` takes its token from the Azure CLI by its own command and holds it only in memory. `role.json` there holds the rights for servers and `role-more.json` those for storage and bills. No test holds the calls against either, so change them together with a call.
- The end of a server at Azure has two parts. Its schedule at Azure frees the machine and leaves the disk and the address, which bill until anyrig deletes the server's group. So `find`, `look` and `is_gone` go by the group, and a freed machine is never taken for one that is gone. A machine whose state Azure does not say counts as running, because an error there would keep it from being ended.

## Vast.ai

- One type there is one offer, because each machine has its own price and owner, and a start takes exactly that one or fails. `rights.json` holds the rights that a key needs, and a test holds it to the calls. So a group of one type has one server there, and `most_servers` in the offer refuses more before any money is set aside.
- A rental there is a container that ends itself by a call from inside with the key of that one rental, because Vast.ai keeps no end of its own that deletes it. Its first process, `engine/access/src/end/container.sh`, asks again until the call is taken. The later end of an extension is written on the rental before the inside one moves, so what stands there is never too early.
- A rental that has stopped cannot make that call, and its disk bills on. Before its agreed end anyrig only names it, because its files would be lost. After that end it is ended like every other server, because the person agreed to that time and money is set aside only until then.
- The price and the time until which the owner rents the machine out are asked again before a server counts as proved, before an extension and when a half-done one is settled, because the answer to a start says neither.

## Akash

- `akash/` talks only to the Console of Akash, which holds the wallet and signs, so no key of a wallet is on this computer. The Console's "there is none" never means gone, because it says so too of what the key may not see. A start that fails there is closed again inside the crate, because nothing above it knows a deployment without a lease. No bill of it is ever called final, because the Console lists a deployment that closed a moment ago neither as open nor as closed. The feature `akash` stays off until a run on a real account has proved it.

## Google Colab

- One session at a time and few starts in an hour (`limits()`), because Google blocks accounts that ask for more. These rules and the pause after a refusal stand in its crate and only ever refuse. No count of calls makes them looser.
- Each new Google login is checked at `tokeninfo`: it has to come from the person's own OAuth client. Without that answer nothing starts, is extended or runs, but an end goes on. An end is refused only when the answer names another client, because the session is then not this login's work.
- Commands, their limits, `stop`, `push` and `pull` go over the session's own link. A shell and `forward` need ssh and are refused, and so is `clean`, because a session goes with all its folders.
- Only a person lifts a sign of a block, with `anyrig unblock` at a terminal, because more requests make a block worse.

## The fake

- `Fake::be_a_market` makes it rent strangers' machines as containers. The first process of such a container is the real text that anyrig sends, and it runs for real over the files of that server, so its tests run only on Linux. It ends with its server and, when a test was killed, by itself.
- `own.rs` stands in for a person's own servers: `sshd` doors with a home, a host key and an agent of the test's own. There the scripts of `engine/access/` read `/proc` through `ANYRIG_TEST_PROC`, so that a test can show them a restart or a number that was given out anew.
