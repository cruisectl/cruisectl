# cruisectl on macOS

Boards, stories, pull requests, pipelines, shells and the programs that [write and check stories](stories-with-ai.md) work as on Linux. This page says what is different.

## Install

[Install cruisectl](install.md) with the same command as on Linux. It needs a Mac with Apple silicon. On a Mac with an Intel processor, you can [build it with Cargo](install.md#with-cargo).

## Agents

Claude Code works [in a terminal](agent-in-a-terminal.md) and [by itself](agents.md). The other programs don't start as agents. cruisectl can't start an [app to try it](try-the-app.md) either, so in a repo whose settings name one with `start`, no agent works by itself. The form in which you start an agent says so too.

The agent runs in the sandbox of macOS. As on Linux, it changes only its work folder, sees neither the rest of your home folder nor your keychain, and reaches only the service of its AI and the servers you allow. [What agents can read, change and reach](data-and-access.md#what-agents-can-read-change-and-reach) has the details. These things are weaker or different:

- **Memory:** macOS has no fixed limit for it. cruisectl looks once a second and ends a setup, a run of the tests or an agent by itself that takes too much. Before that, a fast one can slow down your Mac, and nothing limits all of them together. macOS can also miss memory which a program has copied but not used yet. As on Linux, nothing limits an agent in a terminal, since you sit beside it. Unlike there, nothing limits the Git that reads the commits of an agent either, until its time is over.
- **The end of an agent:** on Linux, nothing in the sandbox can outlive the agent. On macOS, a small part of cruisectl in the sandbox ends the rest. An agent can end that part or keep it from working. Then some of its programs may go on running, in the sandbox and without the internet, but they can still change the work folder. If cruisectl knows of such programs, it says so. Until you have restarted your Mac, it starts no other agent in that folder, and doesn't push, put aside or delete what is in there.
- **Servers on your Mac:** they are closed to the agent, because the sandbox can't tell its own servers from yours. So tests that start one on `localhost` fail. `local_port` opens a single one of yours, as on Linux. `localhost_on_macos = true` in the settings of the repo opens `localhost`. **The agent then reaches all servers on your Mac**, such as a database or a proxy that leads to the internet. **And others in your network can reach a server that the agent or a test starts**, if it listens at all addresses, as many do.

  So use it only if nothing important runs on your Mac without a password, and not in a network with strangers, unless the firewall of macOS blocks all incoming connections.
- **Git:** the agent gets a `git` that finds its Git folder. `/usr/bin/git` by its full path and programs that read `.git` themselves, such as some prompts and editors, see that there is one but can't read it. Submodules don't work. Neither does the path of the work folder as the name of a repo, as in `git clone . copy`.
- **Other programs:** the agent can find out which process numbers are in use, but not what runs there.
- **Shells:** in `/bin/sh` and `/bin/bash`, a text after `<<` fails with "cannot create temp file for here document" if the agent can't change the folder it is in. These old versions need a file for the text. zsh and a bash from Homebrew work.
- **Homebrew:** the agent can read and run what is in `/opt/homebrew`.

Claude Code keeps your own login in the keychain, and the agent can't reach that. So it needs a login of its own, for which cruisectl shows you the command. That login is in a file which only your user can read, as on Linux.

## Tokens

Your tokens are in your login keychain, as entries named `cruisectl`. After an update, macOS can ask whether cruisectl may use them, because it is another program then. Choose **Always Allow**, or it asks again. Over SSH the keychain is often locked: `security unlock-keychain` opens it.

## Keys with Alt

The key is called Option on a Mac, and most terminals type signs such as `∆` with it. To use the keys with `Alt`, change this first:

- **Terminal:** Settings, Profiles, Keyboard, "Use Option as Meta key"
- **iTerm2:** Settings, Profiles, Keys, "Left Option key", `Esc+`
- **kitty:** `macos_option_as_alt yes` in `kitty.conf`

Other terminals have a setting for it as well. Everything also works without these keys, for example with `Ctrl+w` and a letter for panes. While you type in a terminal, press `Ctrl+q` before that. The last line doesn't show keys with `Alt` on a Mac, except for [your own](keys.md#your-own-keys). For `F12` and the other function keys, you may have to hold `fn`.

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
