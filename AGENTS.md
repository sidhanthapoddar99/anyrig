# anyrig — agent brief

anyrig starts machines on AWS, Google Cloud, Azure, Akash, Vast.ai, Google Colab and a person's own servers over ssh. It runs work on them, moves files, tracks cost, and makes sure nothing bills past its limit. It is one Rust program (`apps/anyrig/`) with a command line, a terminal UI and a small web app (`apps/web/`) packed inside it. It is installed once per computer, and other tools build on its command line and JSON output.

This brief is a contract: audits compare the repo against it, not against a general standard. Keep it matching reality. Update it in the same change that re-decides a choice, because a brief that lags the code reads as drift.

## Working rules

These bind every agent on every change.

### Money and safety

- Never start, extend or end anything on a real cloud account without Sid's yes for that run, because it spends real money. Tests use the fake provider and the stand-ins for AWS and Google Colab on 127.0.0.1, and never read a login of this computer.
- Every test sets `ANYRIG_HOME` to a temporary folder, because the real `~/.anyrig` holds a person's servers and keys. `ctl dev` uses `data/dev-home/` for the same reason.
- A login or key of a provider never lives in anyrig: not in its config, its database, its logs or this repo. A profile only names the login that the provider's own config holds. Commands are kept through `secrets::hide`.
- When the code cannot be sure of an answer, it returns an error or "cannot tell", because a wrong answer that looks right hides a running server.
- Only a server that has its proof in the home's `servers/` folder is ever ended or changed, and only while the provider shows what the proof says, because a tag or a name can be copied. The proof is written before the provider is asked, and removed once the provider says that exactly this server is gone. The server's key in the home's `keys/` folder lives exactly as long, because without it nobody gets into a server that still runs.
- A start gives a server back only when ssh works on it with the host key that anyrig gave it, or, where no ssh reaches it, when it carries the mark with its record's ID, and when it has proved its end. Otherwise the server is ended again, because one that nobody can reach only costs money.
- Where a provider cannot end a server by itself, `engine/access/src/end/` does it with one timer inside the server, for one absolute time. In a container without systemd that timer is its first process, which asks the provider again and again to end it, because a container that only stops bills on for its disk. Only the engine writes, reads and moves it, and the provider hands its boot script over unread, because every such provider needs the same proof. At no moment is the server without an end: the new timer is checked before the old one goes. Where neither the provider nor ssh can end a server, `engine/access/src/link/end.py` ends it from inside. That is the weakest end, because the person's own commands can stop that program, so a plan says it before anybody agrees.
- What is kept without a server follows the same rule: a bucket, a snapshot or an image has its record, its date and its proof in the home's `kept/` folder, and only `engine/storage/` makes and deletes one. A bucket for files is never deleted by its date, because it may hold the only copy, so a person deletes it, with its name and the number of its files. A file that nobody agreed to lose stays, and then the bucket stays too. `apps/anyrig/engine/README.md` has the details.
- A signed address or a password for a registry goes to a server only over the input of `ssh` or of the link, because everybody on it can read a command line.
- The boot script holds no secret but the server's first host key, because the account and every program on the server can read it. The engine replaces that key over the first connection.
- A provider's "I do not know this server" is no proof that it is gone while its start is recent, because AWS says so of servers that run. `is_gone` gets the moment of the start for that.
- An `anyrig.toml` in a project's folder is hostile until it is checked, because it comes with a cloned repo. It can only make less of what the person's own config allows: providers, a region, dollars a day, hours, a name, labels, and an image by its name in the person's own list. An account, an address, a command, an unknown key or the label `idle-ok`, which would hide an idle server, refuses the whole file, and nothing starts or gets a later end from that folder until it is corrected. Looking and ending always work.
- A program starts a server only where an `anyrig.toml` is in force, because the project then said so. A person at a terminal needs none.
- Before a start, an extension or an end, `engine/actions/src/settle.rs` compares the records with what the providers list, within a time limit. Without an answer from the provider that would be paid, a start and an extension are refused, because nobody knows then what still costs money. An end never waits for that look and never fails with it.
- No server's end depends on the background service (`engine/watch/`), because it can be stopped or killed at any moment. It only looks sooner than the next command would, and it ends nothing that recovery would not. A look asks the provider and never the machine, because a call there keeps an idle one awake. Only the look at the use that rides on it reads a machine, over ssh and never over a link.
- `anyrig run` holds a lock for as long as its job is at work, and the server's record names that job. Recovery, and so the service too, never ends that server while the lock is held, and ends it once the lock is free, because then nobody is left to do it. A program that dies writes nothing down, so the lock is asked anew each time.
- What a past server did cost is told again by a person only when its record is damaged: `anyrig cost <ID> <dollars>` asks at a terminal, takes no `--yes` and no `--json`, and keeps who said it and when. It refuses an open server and any amount below a known one, because the caps count on it.
- `anyrig cli` runs the provider's own program. A command that starts a server is refused, and so is one that nobody here can tell, because a list of what starts servers is never complete. `--force` runs both and warns. Which words do what stands in the provider's crate.
- `anyrig ps --all`, `types`, `regions`, `prices`, `choose` and `status` only look. They write no record and offer no way to end what this computer did not start.
- Nobody is asked for a server that replaces a lost one of a fleet, fills a pool or carries on with a job. A person agreed once to a `Frame` (`engine/actions/src/frame.rs`): the machine or the need, the region, the logins, the highest price of an hour and an end, with a limit in dollars for all of it. Only a person turns a pool on, and outside of a project. A server belongs to its fleet, pool or model by the request key in its own record, and `engine/lifecycle/` finds the limit by that key, so it holds for an extension too.
- A served model listens on 127.0.0.1 of its server and is reached only by a forward that listens on 127.0.0.1 here, because a model server has no real lock. Its secrets go over the input of `ssh` into a file for its user alone. Records, logs and process lists hold only their names. An image runs only with a named version or digest.
- Never send a `.env` file to a server, and never read or edit `~/.ssh`. The key of an own server is a path in the config that only `ssh` opens.
- A person's own server is no provider: it is an entry in the config, a record of its own kind and ssh, because nothing there can be started, ended or billed. It has no end (`Host::end` gives none) and no proof, and the caps, the recovery and `down` pass over it. What its hours cost is the person's own price, in no total and no cap.
- Nothing is sent to an own server before somebody confirmed its host key, a person at a terminal or a program that names the fingerprint. `--yes` confirms none and no screen does, because the key has to be compared on the server itself.
- Work goes to three kinds of machine: a rented one over ssh, a rented one over its provider's link, and a person's own over ssh. `engine/access/src/host.rs` settles once which one it is (`Route`), so no command asks for it itself. What needs ssh, such as a shell or a forward, goes through `Host::over_ssh`, which refuses a link before the machine is touched. Every run, push and pull is one function over both ways, and what comes back is as hostile over either.
- An own server is never ended, so anyrig cleans up there with care. `engine/access/src/clean/` deletes only a folder that a push of this computer made, and `engine/access/src/left.rs` ends a process only by what proves that it belongs to that run, never by its number alone. A Mac can never say that nothing of a run is left, so a person closes such a run with `anyrig stop <run> --close`.

### Code

- Use `ctl` to run and build. Run tests through `fastgate run --changed main` so the guard gives them empty homes and blocks provider commands. Use `fastgate gate --delta main` for all checks on the branch and `fastgate gate --all` for the whole repo.
- Crates are grouped under `apps/anyrig/`: `shared/`, `data/`, `providers/`, `engine/` and `interface/`. Groups are folders, because a `providers` crate would pull every cloud library into the engine.
- `apps/anyrig/dependencies.toml` lists which crate may use which, and `ctl check` fails on any other edge. Change it with each new edge and say why. `ctl check` also requires each user of `anyrig-http` to enable `only-here` in standalone tests.
- Each provider is its own crate. It uses only `providers/contract/` and `shared/`. It never reads the config or the database, and never uses another provider or the engine, because the rules about money live once, above all providers.
- Both screens show only what `engine/inventory/` works out, or `engine/fleets/` for fleets, pools and models, and never add up a cost themselves, because two sums would show two numbers for one thing.
- What counts against a cap is added up only in `engine/caps/`, for the screens and for a start alike, because a screen must never show room that a start does not find. Whoever sets money aside asks the caps inside the same change of the database that writes it down, because two starts would otherwise find the same room. The dollars a day of a project are one more cap there, and never stand in for a cap of the person's own. A cap in units, such as Colab's compute units, stands beside the caps in dollars and opens no room in them, and dollars that come out of a unit stand with the rate and its source.
- A bill, a credit and a balance open no room in a cap, because they come late. `engine/money/` puts them beside anyrig's own count and names every difference, also the one that nothing explains. What a provider charges for goes out only after a person's yes to the price, once and never again by itself, and is written down first, because it costs also when its answer is lost.
- What a provider does not say of a type is shown as unknown and never fits a need, because a guess would rent the wrong machine. `engine/catalog/src/need.rs` decides it for every way in. A price that nobody knows never wins a choice.
- Where a job runs is decided once, in `engine/catalog/src/choosing/`, which asks nobody and reads nothing. `engine/actions/src/choose/` brings it everything that counts, and all of it goes into one number: the person's own rate, a least charge, traffic, what a reservation pays for already. The credit that is lost soonest comes first, then that number, then the names, so the same facts always give the same machine. Only a quote chooses, and the start carries what it chose, because a person says yes to one machine and one price. The account that pays never changes silently: without a name it is `defaults.account`, and only the word `any`, or no default at all, lets anyrig choose it. How a choice works stands in `apps/anyrig/engine/README.md`.
- Kept lists of types, prices and regions serve only looking around, always show their age, and have a limit in size and age. A start asks the provider anew and is refused when the price has risen. What a provider sent is hostile until it is checked, also when it comes out of the database. Only the service reads prices by itself, at most once an hour, and `catalog.refresh` turns that off.
- Several accounts are asked at once through `engine/actions/src/ask.rs`, each with a limit, because one silent provider would hold up all. Only questions go that way, never a change, because nobody hears how a late one went.
- A page that is not built yet stands in `interface/pages/` as planned, and both screens draw it from that description, with no invented number.
- Every request to a provider is counted before it goes out, and a refusal slows down every program of the home: `shared/base/src/manners.rs`. Looking around waits for that, what an end needs never does, and no layer sends the start of a server twice. `apps/anyrig/providers/README.md` has the details.
- One `look_many` can only say that servers are well. Whatever is missing or different in it is asked about alone, because a list can be short, and what has to end is settled first, at every login.
- Every limit before a start is asked in `engine/actions/src/beforehand.rs`, before anybody agrees and before money is set aside. Quotas and reservations are only looked at. A full quota refuses a start only when the provider said so just now, and the caps count the full price whatever is reserved, because a discount can go to another server at any moment.
- The engine names no provider. What a provider cannot do is stated through the contract, so no rule needs a special case.
- The rules of each single provider are in `apps/anyrig/providers/README.md`. Read it before you change one, because most of them keep a server from billing on without an end. Those of a single part of the engine are in `apps/anyrig/engine/README.md`.
- The feature `aws`, off by default, builds that provider in. It stays off until a run on a real account has proved it. The tests turn on its feature `only-here`, with which it reaches no address but 127.0.0.1 and takes a login only from files that are named. A release build with `only-here` does not compile. Only tests use `providers/aws-stand-in/`, which answers as AWS documents it. The engine's own tests run over it too.
- `engine/lifecycle/src/ends.rs` refuses an end that the provider cannot hold before a person agrees to it, and gives the one that the provider will really keep, because money set aside for another end is a wrong number. `Step` in the contract says from where a provider counts: on the clock, or from the begin of the server. A later end counts from the old one, which is whole steps from that begin.
- Only tests use `providers/fake/`. It never ships in a release. `cargo test` builds the program with it and with the step points, through the dev-dependencies of `interface/cli/`; `cargo build` never does. A home with a fake cloud in it runs on that cloud's clock, because the fake decides by it whether a server has ended.
- A command that costs money or ends a server shows first what it would do, with the numbers of `engine/caps/`, and only `y` goes on. `--yes` and `--json` go on without a question, because a program has nobody to answer. Without a terminal and without either it refuses, because no answer is no yes.
- The background service starts with the first command that leaves a server open, once for each home, and goes when nothing is left to watch. Whether it runs is said by the lock `service` and by nothing else, because a process ID or a file stays behind after a kill. Nothing outside the home is installed for it: no systemd unit and no start at login.
- `anyrig web` hands the browser a private file in the home that leads to the page, because every user of the computer can read the arguments of a program and the key would stand there. A program for tests opens no browser but the one that `ANYRIG_TEST_BROWSER` names.
- Lists of a provider are shared between the programs of one home for a few seconds, through `engine/actions/src/share.rs`. A price that somebody agrees to, a start, an end and every proof are asked for anew, because an old answer there costs money.
- Only `engine/access/` calls `ssh`, always with the config that it writes for that one server, because the person's own `~/.ssh` may send a connection elsewhere. It is the system's own program, because an ssh library would be one more thing to keep safe.
- `anyrig push` sends no `.env` file, however it is spelled and wherever it lies, and also no other name of one, such as a link or an editor's copy. The rule stands once, in `engine/access/src/copy/names.rs`. Templates such as `.env.example` go.
- Before a folder first goes to a machine that belongs to a stranger, a person is asked, once for each folder and provider. A program without that yes gets the cause `not-opted-in`. The question stands once, in `engine/actions/src/strangers.rs`, and no setting switches it off, because the owner of such a machine can read every file on it.
- What a server sends in a pull is hostile until it is checked. `engine/access/src/copy/unpack.rs` unpacks it itself, and never the `tar` program of this computer, because each `tar` refuses something else. It takes no more than the server named before, and no git folder, because git runs what the settings in one name.
- What a person or a program asks for goes one way: `engine/actions/` opens the engine, settles what is left over, quotes, starts, extends and ends, and has the words for each. The command line, the terminal UI and the service only hand it over, because three ways would drift where money is spent.
- A screen's work is a job in `engine/actions/src/jobs/`, on a thread of its own, under a key that the screen made once for its form. The same key gives the same job back, so a second click or a second page starts nothing twice. The job goes on without the screen. A program that ends first stops its starts and says what is left, and an update waits until nothing is at work.
- A change through a screen carries what the person saw: the most it can cost, for a start the project file in force, and for an extension the new end. The engine refuses it when that no longer holds, because prices and caps move behind an open form.
- No single key and no single click starts, extends or ends anything. A start and an extension have a question of their own, and an end needs the whole name typed, or the count for several. A yes counts only half a second after its question came up in the web app, and never from a held key.
- Under `/api` a question that goes to a provider is a POST too, although it changes nothing, so that no other page can make anyrig ask. A page asks when it opens and when somebody says "Ask again", and never by itself. A page that opens never asks what a provider charges for, such as a bill: it shows the one that is kept, and asks only after a yes to the price.
- Under `/api` only a POST changes anything, and only with the token, from the service's own page, under the name of this computer, and from a page of the same version. Tests in `interface/service/src/tests/actions.rs` hold each of these.
- `engine/usage/` only looks and tells. It ends, starts and extends nothing, because a quiet server may still be wanted. What nobody saw is "not known": never 0, never idle and never busy, because a zero would call a busy server idle. A sum with such a time in it says "at least".
- `/api/live` is one answer that never ends, a line for each change, by this service or by any other anyrig on this computer. It is no EventSource, because that cannot send the token. A page that nobody looks at lets go of it, because a browser opens only a few connections to one address.
- A background job is in `engine/jobs/`, and nowhere else. `anyrig run` is the other thing: it stays with its command and ends its server with it. It is written down before its server is asked to begin it, begins at most once on a server, and never begins again once it ended or was stopped. Its output is brought here from the number of bytes that are here, and counts as whole only when both sides have the same SHA-256. A server ends early only when all of a job is here or in its bucket, or when the job never began there. The wish to stop a job is written down first, so no other server starts for it, whatever its own one answers.
- Another server for a job starts only with one most and one longest time that a person set for all of them, and only once the provider says that the one before is gone. A server that somebody ended, or whose end nobody can explain, gets no other one, because that would spend money on work nobody wants. The job must also have been seen running until its server went, by this computer or by the bucket for its saves, because a command that had ended would otherwise run again. Each try counts the money and the time anew, with the servers that did not come up. Where the person left the place to anyrig, each next one is chosen anew by the same choice, at the prices, caps and quotas of that moment, and only among the logins that they agreed to then.
- A spot server counts against every cap with its price on demand, which is the most that it can cost, also once it is gone. The cost that a screen shows for it goes by the price of its start, because nobody tells anyrig when that price moves. A choice compares it at its price of that moment and says both prices, and a spot price that nobody knows wins no choice. Why it is gone is asked only after the provider said that it is.
- A server is rented for an hour at least. `engine/lifecycle/` refuses less, so every way in keeps to it.
- Both the command line and the terminal UI write money, times and states with `shared/types/src/words.rs` and `engine/inventory/src/standing.rs`, because two wordings would look like two states.
- Code that spends money or ends a server marks each step with `steps::reached("…")`, and a test kills the program at each one, because a crash there can leave a server nobody finds. Only tests turn the `step-points` feature on.
- The files in `apps/anyrig/schemas/` are generated from the answers. A test fails when they differ, and its first lines say how to write them again.
- A crate never re-exports another crate's items, because that would hide an edge from the rule. An app never imports from another app. The web app reaches the program only through `/api`.
- Every `--json` answer and every answer under `/api` has the same envelope with its schema number, because other programs read them.
- Documentation points at code, never the reverse. A code comment never names a doc page, a plan or a tracker issue, because those move and no test reads comments. Write the rule into the comment instead.
- Settings for development are in the ignored root `.env`. `.env.template` is the contract. The web app has no env file of its own.

### Worktrees, versions and this file

- Work in a worktree, never in the main checkout. Each one lives in a slot, `.worktrees/slot-<n>`, because a slot reuses its warm builds. Pull the default branch in the main checkout first, then run `ctl worktree create <branch>`, which prints the slot's path. Free it with `ctl worktree remove <branch>` after the merge. Never park a placeholder branch in a free slot, and never move or delete a slot.
- `ctl dev` and `ctl build` refuse in the main checkout. `WORKTREE_ONLY=0` lifts that only for a checkout with no slots, such as CI.
- Push, merge into the default branch and publish only when Sid says so. Raise the version in `apps/anyrig/VERSION` only in a release commit, when Sid asks for a release. Land with `fastgate merge <branch>`, which gates the merged tree before moving `main`.
- Load the `project-setup` skill for where things go, and the `project-release` skill before you touch a workflow, the installer or a release.
- Keep this file to current facts, each with its reason. Git holds the history and the tracker holds the plans. `ctl check` fails a brief over 200 lines or one that holds a date.

## Recorded choices

| Axis | Choice |
|---|---|
| Frontend shape | single frontend, `apps/web/`, built by Vite and packed into the program |
| Backend role | one program: the command line, the terminal UI and the local service share its crates |
| Identity planes | none; the service listens on 127.0.0.1 for the person who runs it |
| Sign-in for the web app | `anyrig web` opens the browser signed in, and `anyrig serve` prints a link. Both use a key that works once, for 15 minutes; the page trades it for a token and sends that as a header, never as a cookie, because a browser sends a cookie of 127.0.0.1 to every port. Each start makes a new token, held in memory, because an open page goes on asking the port after the service has stopped, and another user may listen there by then. Only the restart after an update hands the token and the port over |
| Database | one SQLite file in the anyrig home; its numbered changes live beside `apps/anyrig/data/store/` |
| Theme modes | light and dark in both screens; the web app follows the system until a person picks one, the terminal UI follows `tui.theme` |
| Protection tier | none; nothing here faces the internet |
| Checks beyond lint, types, tests and `ctl check` | rustfmt, web build, exclusion of the fake provider from the program, and the folder rules in `.fastgate/rules/`; `fastgate inspect --rules <path>` says which hold for a path |
| Optional pieces added | none |
| Package stage | not a library |
| CI and releases | `gate.yml` on Linux and macOS, then `release-anyrig.yml` for binaries on GitHub |

## Skeletons

- `apps/anyrig/shared/`: `types/` holds plain data and no I/O; `base/` holds the home, files, locks and the node's identity; `http/` sends one request at a time for the providers that write their own.
- `apps/anyrig/data/`: `config/` reads the config file and a project's `anyrig.toml`; `store/` owns the database.
- `apps/anyrig/providers/`: `contract/` is the interface every provider fills in; `all/` is the list the program sees; `aws/` is Amazon Web Services; `google-cloud/`, `azure/`, `vast-ai/`, `akash/` and `google-colab/` are each behind a feature of their own that is off; `fake/`, `aws-stand-in/` and `google-colab-stand-in/` are for tests.
- `apps/anyrig/engine/`: what anyrig does with servers (`lifecycle/`), how a person or a program works on one, over ssh or over its provider's own link (`access/`), the one way in for every screen and command (`actions/`), what they cost and what is left of each cap (`caps/`), what there is to see (`inventory/`), the background service (`watch/`), what is kept without a server (`storage/`), work that goes on alone (`jobs/`), fleets, pools and served models (`fleets/`), bills and credit (`money/`), every type and where to run (`catalog/`), how busy a server is (`usage/`), and its own update (`update/`).
- `apps/anyrig/interface/`: `cli/` builds the `anyrig` program; `tui/` is the terminal UI; `service/` is the local API and serves the web app; `pages/` is the one list of pages both screens draw their menus from.
- `apps/web/src/`: `routes/`, `layout/<name>/`, `modules/<name>/`, `components/`, `lib/api/`, `styles/`. The parts of a start, an extension and an end that several modules need are in `components/act/`. A route picks a layout and mounts one module. A module never imports a route, a layout or another module. Only `lib/api/` calls the service, and it checks every answer with zod.

## Tripwires

Crossing one obligates the restructure, or a deferral recorded in the tracker.

| Tripwire | Restructure |
|---|---|
| A source file over 300 lines | Consider a split. Past 500, `ctl check` warns; record `size-cap <path>` under Exceptions for a file that stays long on purpose. |
| 10 files in one module folder | Subdivide inside the module. |
| A provider crate that is slow to build | Split it into crates inside its own folder. |
| A route file over 50 lines, or a component over 150 | Move logic into a module or a component. |
| A helper used in two crates | Move it to `shared/`. |

## Styling

- `src/styles/tokens.css` holds every raw colour and size. Components use utilities such as `text-fg-2`. No hex, no raw px and no `var(--…)` in a component, because the tokens could not change it later. A test holds every text colour to WCAG AA on every ground it stands on.
- The sizes, the type and how amounts and lists break are in `apps/web/README.md`. Read it before you change what a page looks like.
- `public/theme.js` sets the theme before the first paint. It is a file of its own, because the service allows no script inside the HTML. It allows no code made at run time either, so look at a new library once on the real service: the dev server sends no such policy.
- An address of a page goes through `components/page-link.tsx`, because the menu comes from the service and no type knows it. A test looks up every address in the source.
- What config.toml holds is not known while it cannot be read. A page then says "not known" and never "none".
- The logo comes from `assets/`, black on light and white on dark.
- After a change a person can see, look at it in light and in dark.

## Exceptions to the standard layout

- There is no `docker/` and no data core, because anyrig is a program on a person's own computer. The template's `docker/`, `scripts/container/`, `scripts/db/`, `scripts/admin/`, `scripts/test/`, their verbs, and the compose, image and migration rules of `ctl check` are deleted. Leave them out when you sync the template. `scripts/common/` stays whole, because `ctl check` compares it with the template.
- The crate groups sit directly under `apps/anyrig/`, with no `crates/` folder between, because it only made every path longer.
- `scripts/config/_crate-checks.sh` is an added rule of `ctl check`, over `apps/anyrig/dependencies.toml`.
- `scripts/build/build.sh` is an added worker: `ctl build` builds one program here, not images.
- There is no `apps/packages/`, because one frontend has nobody to share with.

## Stack

| Area | Pick |
|---|---|
| Program | Rust, pinned in `apps/anyrig/rust-toolchain.toml`; clap, tokio, axum, rusqlite with SQLite inside |
| Web app | TypeScript, React, Vite, TanStack Router, Tailwind, zod; versions pinned in `apps/web/package.json` |
| Development | mise, bun, jq; versions pinned in `.mise.toml` |

## Commands

`ctl --help` lists every verb, and `ctl <verb> --help` explains one. The list is not copied here, because a copy drifts.

- `ctl dev` builds the service once and runs it, and runs the web app with reload. `ctl build` writes the one program to `bin/anyrig`.
- `ANYRIG_HOME=data/dev-home cargo run --manifest-path apps/anyrig/Cargo.toml -p anyrig --example samples` fills an empty development home with invented servers, work and costs, so the screens have something to show.
- The terminal tests of `anyrig-tui` and `anyrig` need `python3`, because safe Rust cannot start a program in a terminal of its own.
- `ctl check` proves the layout, the crate rules and this brief. It runs no test.
- A plain `cargo build` works without the web app and shows a placeholder page. A release build stops when `apps/web/dist/` is missing.
- No edit starts a Rust build. Finish every edit of a change first, then run `ctl dev --build` once, because each build in between rewrites whole binaries on disk and nobody can use a half-finished change. Never add a watcher that compiles, such as watchexec, cargo-watch or bacon.
- Leave `CARGO_INCREMENTAL` on, and never share one `CARGO_TARGET_DIR` between checkouts, because they would rebuild each other's crates.

## Review passes

A review pass is a check by a second model or a person, on a frozen state. Offer one in a line with its reason, and wait for a yes.

| Pass | When |
|---|---|
| Adversarial review of code that spends money or ends servers | before it first runs on a real account |
| Security review | before another computer can reach this one |
| The `project-setup` audit | on request |

## Deciding alone

- Decide and keep going: wording, names, the order of steps, test names.
- Decide and record here: a structural choice, or an exception to the layout.
- Stop and ask: a push, a publish, anything that costs money, a delete outside the repo, a question about what anyrig should be, or a change to a recorded choice above.

## Escalation

For a structural decision this brief does not cover, load the `project-setup` skill and follow it. Do not improvise a pattern inline, because the next agent cannot find it.
