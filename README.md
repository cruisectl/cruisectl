<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-on-dark.svg">
    <img src="assets/logo-on-light.svg" alt="cruisectl" width="400">
  </picture>
</h1>

cruisectl is a terminal UI for issues and pull requests, with a new harness for coding agents.

Use cruisectl to:

- Move, rank and plan issues on a board and in a backlog
- Write and edit issues, comment and log time
- Start and complete sprints
- Look at pull requests and their changes
- Follow pipeline runs, see why a job failed and read its log
- Run shells and coding agents side by side, which keep running in the background
- Hand issues to coding agents that work by themselves

![The board of the demo, with made-up issues](assets/demo.png)

The picture shows the demo, which has made-up data and agents.

cruisectl is in early development. It works with Jira Cloud and GitHub. Most changes on GitHub and in Jira have only been tested against mock servers so far. The focus is on functionality for now, and the look is still changing. The [roadmap](#roadmap) shows what is planned.

## Agent harness

**This part is new.** It has only been tried with Claude Code in a small test repo, so start with a test repo too. The harness runs agents like a small factory: you queue issues from your backlog, and each one becomes a pull request that was checked before your team sees it.

1. cruisectl checks whether an issue is clear enough, and asks you if something is missing.
2. An agent plans the change, writes the code and tests it. Several agents can work at once, each on its own branch and in its own folder.
3. cruisectl runs the tests itself and opens a draft pull request.
4. The pipelines run, and a second agent that didn't write the code reviews it. The first agent fixes what they find. After a few rounds, cruisectl asks you.
5. You check the result and decide whether it goes to your team. Agents never merge.

Agents run in a sandbox. They can't read your home folder or your SSH keys, and they reach only their own AI service and the servers you allow. Every issue has a limit for time, and one for cost if the agent tells its price. You can pause an agent, or take over its work by hand.

You can also [start an agent in a terminal](docs/guide.md#an-agent-for-a-story) and work with it yourself. Then you check, push and open the pull request.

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

| | Works today | Planned |
|---|---|---|
| Issues | Jira Cloud, and [GitHub Issues](docs/guide.md#issues-on-github) to read, comment on and move | GitLab Issues, Linear, creating and editing GitHub Issues, and starting agents for them |
| Pull requests and pipelines | GitHub | GitLab |
| Coding agents | Claude Code. OpenCode, Codex, Gemini and local models work too, but haven't been tried by themselves with a real login yet | GitHub Copilot CLI |
| Systems | Linux | macOS |

## Contributing

See the [contributing guide](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). Report security problems [in private](SECURITY.md).

## License

[Apache 2.0](LICENSE)

cruisectl is an independent project. It is not affiliated with or endorsed by the makers of the services and agents named here. Their names are trademarks of their owners.
