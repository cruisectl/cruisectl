# cruisectl on macOS

Boards, stories, pull requests, pipelines, shells and the programs that [write and check stories](stories-with-ai.md) work as on Linux. This page says what is different.

## Install

You need Rust and Apple's command line tools, which `xcode-select --install` gets. Then [install cruisectl](../README.md#install) with the same command.

## Agents

The sandbox in which cruisectl runs agents needs Linux. So no agent [works by itself](agents.md) here, and the form for a story says so.

Claude Code, Codex and Antigravity CLI start [in a terminal](agent-in-a-terminal.md), where you work with them. **They have no sandbox there.** Such an agent can read and change everything that you can, use your logins and reach the internet, as if you had typed its name in your own terminal. The text of a story comes from other people and could try to mislead it. Before the first start, cruisectl shows you a warning and waits for your yes, which it keeps in the file `agents-without-sandbox` in the data folder. Delete that file to see the warning again. OpenCode doesn't start, because only the sandbox and the settings that it gets there keep it safe.

This is different from the page about agents in a terminal:

- The agent uses your own login and settings of its program. What it asks before it does something is up to these settings.
- It commits with your Git, right on the branch of the story, and gets a work folder of its own as on Linux. cruisectl doesn't stop it if another branch is checked out there.
- The `setup` of your settings doesn't run, `copy_files` copies nothing, and `tools`, `package_servers` and `continue_after_limit` don't count.
- cruisectl can't go on with the agent after its end, and doesn't hear of its usage limits. Start a new one for the story: it finds the files as they are.

## Tokens

Your tokens are in your login keychain, as entries named `cruisectl`. After an update, macOS can ask whether cruisectl may use them, because it is another program then. Choose **Always Allow**, or it asks again. Over SSH the keychain is often locked: `security unlock-keychain` opens it.

## Keys with Alt

The key is called Option on a Mac, and most terminals type signs such as `∆` with it. To use the keys with `Alt`, change this first:

- **Terminal:** Settings, Profiles, Keyboard, "Use Option as Meta key"
- **iTerm2:** Settings, Profiles, Keys, "Left Option key", `Esc+`

Other terminals have a setting for it as well. Everything also works without these keys, for example with `Ctrl+w` and a letter for panes. For `F12` and the other function keys, you may have to hold `fn`.

## Notifications

They are sent with `osascript`, so macOS shows them as those of Script Editor. If none arrive, open Script Editor, run `display notification "test"` and allow it to send notifications.

[Sounds](notifications.md) are played with `afplay`, which knows `.wav`, `.aiff`, `.mp3` and `.m4a` files.

## Files

| What | Where |
|---|---|
| Settings | `~/Library/Application Support/cruisectl/<profile>.toml` |
| Data, logs and your panes | `~/Library/Application Support/cruisectl/<profile>/` |
| Socket of the engine | `run` in the folder of the data, or if that path is too long, `cruisectl-<number of your user>/<profile>/` in `$TMPDIR` or `/tmp` |

Where another page names `~/.config/cruisectl` or `~/.local/share/cruisectl`, take these.
