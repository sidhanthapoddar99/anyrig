# Changelog

## [Unreleased]

This will be 0.1.0, the first release. It sets anyrig up on a computer. It does not start servers yet, and it never contacts a cloud.

### Added
- Install anyrig with one line in a terminal on Linux or a Mac, on Intel, AMD or ARM. It needs no admin rights, and it checks the download before it puts anything in place.
- anyrig keeps everything in one folder of your own, `~/.anyrig`, which only you can read. Set `ANYRIG_HOME` to use another folder.
- Write your accounts, spending caps and own servers in `~/.anyrig/config.toml`. A misspelled setting is an error that names the line, and a password or key in the file is refused, because logins stay with each provider's own tools.
- Every command can answer in JSON with `--json`, for scripts and coding agents. Each refusal has a stable name, its own exit code and the command that fixes it.
- `anyrig serve` opens a small web page on this computer that shows the version. It is part of the one program, so nothing else has to be installed.
- `anyrig status` shows where anyrig keeps its files, how many servers are still open, and what needs you.
- `anyrig update` brings anyrig to the newest release, and a running `anyrig serve` moves to it by itself. `anyrig update --pin 0.1.0` keeps it at one version until you run `anyrig update --unpin`.
- In a terminal, anyrig says when a newer version is out. It looks at most once a day and never installs one by itself. To stop that, write `look = false` under `[update]` in the config.
- `anyrig uninstall` removes the program and keeps `~/.anyrig`. It refuses while a server is still open. `--purge` deletes the settings and records too.

[Unreleased]: https://github.com/sidhanthapoddar99/anyrig/commits/main
