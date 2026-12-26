<p align="center">
  <img src="assets/logo-light-border.svg" width="200" alt="An octopus reaching out with all its arms, the anyrig logo">
</p>

<h1 align="center">anyrig</h1>

Compute from anywhere, in one tool. anyrig starts machines on AWS, Google Cloud, Azure, Akash, Vast.ai, Google Colab and your own servers over ssh. It runs work on them, moves files to and from them, tracks what they cost, and makes sure nothing bills past its limit.

It is one Rust program with a terminal UI, installed once per computer. Other tools build on it through its command line and JSON output; fastgate's remote CI is the first.

Status: planning. Nothing to install yet.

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

Install [fastgate](https://github.com/sidhanthapoddar99/fastgate) 0.9.2 or newer. Run `./ctl setup` in the worktree. Use fastgate for tests so each command gets a temporary home and the provider programs are blocked. The tests use a fake cloud and local stand-ins. They need Python 3 for terminal tests.

```sh
fastgate plan --changed main     # show which tests the branch reaches
fastgate run --changed main      # run those tests
fastgate gate --delta main       # check the branch, including uncommitted edits
fastgate gate --all              # check the whole repo
```

The gate runs Rust tests and doctests, Clippy, rustfmt, Vitest, TypeScript, Oxlint and the Vite build. It runs `./ctl check` and checks that the program ships without the fake provider. A pass can be reused while its inputs stay the same. Only exit 0 counts as green.

With approval, use `fastgate merge <branch>` to land a committed worktree branch. It checks the merged tree before moving `main`. Pushing is a separate step. A successful gate on a push to `main` lets CI release a new version.

## License

MIT. See `LICENSE`.
