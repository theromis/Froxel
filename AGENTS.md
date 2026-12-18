# Agent instructions

The project rules are in [CLAUDE.md](CLAUDE.md): layout, tests, MCP parity,
formatting, releases, and Git. They apply to every agent, not only Claude.

Before starting, read [docs/progress.md](docs/progress.md): the current
state, what changed recently and why, the rules this machine adds (one heavy
build at a time under `lockf -k "$HOME/.cache/one-build.lock"`, push
only when the user says so), and how to build for and measure on the
attached phones. Update it when the state it describes changes.

Talk to the user in Russian. Everything written to the repository is
English.

## Privacy reviews

Treat author and committer email addresses in Git metadata and automatic
Claude co-author trailers as normal attribution. Do not flag them, change
Git identities or rewrite history to remove them. This exception applies
only to Git attribution. Check file contents, documentation, paths, secrets
and distributed binaries with the rules in docs/releasing.md.
