<p align="center">
  <img src="assets/logo-light-border.svg" width="200" alt="An octopus reaching out with all its arms, the anyrig logo">
</p>

<h1 align="center">anyrig</h1>

Compute from anywhere, in one tool. anyrig is made to start machines on AWS, Google Cloud, Azure, Akash, Vast.ai and Google Colab, and to use your own servers over ssh. It runs work on them, moves files to and from them, tracks what they cost, and ends each rented machine before it bills past its limit.

It is one Rust program with a terminal UI, installed once per computer. Other tools build on it through its command line and JSON output; fastgate's remote CI is the first.

**Status: in development, and not tried on a real cloud yet.** No version is released. No part of it has started, used or ended a machine on a real cloud account, so do not trust it with your money yet. Its tests use a fake provider, local stand-ins for AWS and Google Colab, and an ssh server on the same computer. A normal build therefore leaves every cloud provider out. Each one stays out until a run on a real account has proved it.

## Build it from source

You need [mise](https://mise.jdx.dev), which installs the right Rust and Bun.

```sh
git clone https://github.com/sidhanthapoddar99/anyrig && cd anyrig
mise trust
./ctl setup                      # tools and dependencies
WORKTREE_ONLY=0 ./ctl build      # writes bin/anyrig
```

`./ctl dev` builds and runs it, in a home folder of its own. After editing the Rust code, `./ctl dev --build` builds once more and restarts it. The web app reloads by itself. `./ctl --help` lists the rest.

## Tests and landing

Install [fastgate](https://github.com/sidhanthapoddar99/fastgate) 0.12.0 or newer. Run `./ctl setup` in the worktree. Use fastgate for tests so each command gets a temporary home and the provider programs are blocked. The tests use a fake cloud and local stand-ins. They need Python 3 for terminal tests.

```sh
fastgate plan --delta main               # show which checks the branch reaches
fastgate run --delta main --only tests   # run its tests alone
fastgate run --delta main                # check the branch, including uncommitted edits
fastgate run                             # check the whole repo
```

The gate runs Rust tests and doctests, Clippy, rustfmt, Vitest, TypeScript, Oxlint and the Vite build. It runs `./ctl check` and checks that the program ships without the fake provider. A pass can be reused while its inputs stay the same. Only exit 0 counts as green.

With approval, use `fastgate merge <branch>` to land a committed worktree branch. It checks the merged tree before moving `main`. Pushing is a separate step. A green run on a push to `main` lets CI release a new version.

## License

MIT. See `LICENSE`.
