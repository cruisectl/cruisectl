<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-on-dark.svg">
    <img src="assets/logo-on-light.svg" alt="cruisectl" width="400">
  </picture>
</h1>

cruisectl is a terminal UI for issues, pull requests and coding agents.

Use cruisectl to:

- Move, rank and plan issues on a board and in a backlog
- Write and edit issues, comment and log time
- Start and complete sprints
- Look at pull requests and their changes
- Follow pipeline runs, see why a job failed and read its log
- Run shells and coding agents side by side, which keep running in the background
- Hand issues to coding agents that work by themselves

![The board of the demo, with made-up issues](assets/demo.png)

The picture shows the demo, which has made-up data.

cruisectl is in early development, so expect errors and changes. Try it in a test repo before you let agents work on your own code.

## Agent harness

You choose issues from your backlog, and agents work on them by themselves. The result is a pull request that was checked before your team sees it.

1. cruisectl checks whether an issue is clear enough, and asks you if something is missing.
2. An agent plans the change, writes the code and tests it. Several agents can work at once, each on its own branch and in its own folder.
3. cruisectl runs your test command itself and opens a draft pull request.
4. The pipelines run, and a second agent that didn't write the code reviews it. The first agent fixes what they find. After a few rounds, cruisectl asks you.
5. You check the result and decide whether it goes to your team. Agents never merge.

Agents run in a sandbox. They can't read your home folder or your SSH keys, and they reach only their own AI service and the servers you allow. Every issue has a limit for time, and one for cost if the agent tells its price. You can pause an agent, or take over its work by hand.

You can also [work with an agent in a terminal](docs/guide.md#an-agent-for-a-story). Then you check, push and open the pull request yourself.

## Install

You need Linux, Rust 1.89 or newer and a C compiler.

```
cargo install --locked --git https://github.com/cruisectl/cruisectl
```

To try it with made-up data, without a login, run:

```
cruisectl --demo
```

With [Nix](https://nixos.org), you can try it without installing it:

```
nix run github:cruisectl/cruisectl -- --demo
```

## Docs

- [Setup](docs/setup.md): connect Jira and GitHub
- [Guide](docs/guide.md): issues, sprints, pull requests and terminals
- [Reference](docs/reference.md): keys, commands, settings and files
- [Data and access](docs/data-and-access.md): what is stored, what agents can reach and what is sent

## Roadmap

| | Supported | Planned |
|---|---|---|
| Issues | Jira Cloud, and [GitHub Issues in part](docs/guide.md#issues-on-github) | The rest of GitHub Issues, also with agents, GitLab Issues, Linear |
| Pull requests and pipelines | GitHub | GitLab |
| Coding agents | Claude Code, Codex, Gemini CLI, OpenCode, and local models through OpenCode | GitHub Copilot CLI |
| Systems | Linux | macOS |

## Contributing

See the [contributing guide](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). Report security problems [in private](SECURITY.md).

## License

[Apache 2.0](LICENSE)

cruisectl is an independent project. It is not affiliated with or endorsed by the makers of the services and agents named here. Their names are trademarks of their owners.
