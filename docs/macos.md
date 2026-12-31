# cruisectl on macOS

Boards, stories, pull requests, pipelines, shells and the programs that [write and check stories](stories-with-ai.md) work as on Linux. This page says what is different.

## Install

You need Rust and Apple's command line tools, which `xcode-select --install` gets. Then [install cruisectl](../README.md#install) with the same command.

## Agents

No agent starts, neither [by itself](agents.md) nor [in a terminal](agent-in-a-terminal.md). cruisectl only starts agents in a sandbox, and the one it uses needs Linux. The form in which you would hand over a story says so too.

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
