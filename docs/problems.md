# Problems

What you see, why, and what to do. If your problem isn't here, `cruisectl bug-report` [collects what helps](#report-a-problem).

## No agent starts

| What you see | What to do |
|---|---|
| Agents only run in a sandbox, and it doesn't work here | Install the package `bubblewrap` in version 0.8 or newer. [On macOS](macos.md#agents), agents use the sandbox of the system |
| On macOS, only Claude Code can work in a terminal | Choose Claude Code in the form. [macOS](macos.md#agents) says what else is different there |
| The program of the agent isn't installed | Install it. If it is in an unusual place in your home folder, name that folder [in `tools`](agents.md#programs-in-your-home-folder) |
| The form asks whether an agent may see the code | The repo has no `agents` in your [settings](settings.md#agents). Choose one there and press `Ctrl+s` |
| The agent isn't logged in | Agents have a login of their own. cruisectl shows the command, and `Ctrl+y` copies it |
| A setting in `/etc` stops the agent | It could allow more than cruisectl does. [What agents can reach](repos.md#what-agents-and-tests-can-reach) says more |

`:repos` checks each repo for what is missing, and says what to do.

## An agent asks again and again

| What you see | Why, and what to do |
|---|---|
| A program is missing in the tests, although you have it | Tests don't see your home folder. Name the folder of the program [in `tools`](agents.md#programs-in-your-home-folder) |
| Packages can't be downloaded | Name the server in [`package_servers`](repos.md#what-agents-and-tests-can-reach) |
| Files that Git ignores are missing in the tests | Install them with [`setup`](repos.md#prepare-a-repo), or name them in `copy_files` |
| Address family not supported by protocol | A test needs a socket. That takes [Linux 7.1 or newer](repos.md#unix-sockets) |
| The memory ran out | Give the repo more with [`memory_gb`](memory.md), or let it build fewer things at once |
| A criterion has no proof, although its test passed | The run has to name the test. For Python, [add `-v`](follow-agents.md#when-a-test-counts) |

## Jira and GitHub

| What you see | Why, and what to do |
|---|---|
| Jira refuses something, with a token that has scopes | Use a token without scopes, or [add the ones that are missing](setup.md#a-token-with-fewer-rights) |
| cruisectl can't tell whether a pull request is clean | A fine-grained token may not read checks. Use the login of gh or [a classic token](setup.md#connect-github) |
| A team that has to review has no name | Your token lacks `read:org`. Add it, and type `:sync` once |
| Pushing asks for a password or fails | Git needs [a login of its own](setup.md#a-login-for-git) |
| Workflows can't be pushed | The login of Git lacks the right `workflow`. cruisectl shows the command that adds it |

## Keys and the screen

| What you see | Why, and what to do |
|---|---|
| A key does nothing | Your terminal, tmux or Zellij may keep it. [This table](keys.md#keys-that-other-programs-take) names other keys |
| Keys go to a program instead of cruisectl | You are typing in a terminal. `Ctrl+q` ends that, in Zellij `F12` |
| cruisectl asks for a larger window | It needs 80 columns and 24 rows |
| Selecting text with the mouse doesn't work | Hold `Shift`, or another key in some terminals |
| Colors are hard to read | Start cruisectl again after you change the colors of your terminal. `NO_COLOR=1` shows none |

## Notifications

| What you see | Why, and what to do |
|---|---|
| None arrive on Linux | Install `notify-send`, and start cruisectl from your desktop, not over SSH |
| None arrive on macOS | [Allow them](macos.md#notifications) |
| None arrive at some times | Look for `muted` at the top, and for `quiet` in your [settings](settings.md#notifications) |
| No sound | Set `sounds = true`. Linux needs `paplay` or `pw-play` |

## The engine

The [engine](reference.md#the-engine) goes on in the background after you close cruisectl.

| What you see | What to do |
|---|---|
| It takes long to start | On a slow disk, wait and run cruisectl again |
| After an update, the old version still runs | cruisectl offers to restart it. `cruisectl stop` ends it by hand |
| The database is newer than this cruisectl | [Go back to an older version](reference.md#updates) says how |

## Report a problem

This prints what helps to find out why something doesn't work:

```
cruisectl bug-report
```

It works without the UI and the engine, and also with `--demo` or `--profile`. In a terminal, it shows the report and asks what to do with it. Type a letter and press Enter:

| Letter | What happens |
|---|---|
| `e` | Your editor opens with the report. What you add stays, except for invisible signs and what looks like a token, a password or the path of a home folder. Then you see the whole text again |
| `c` | Your terminal gets it for the clipboard |
| `s` | It's saved in a new file that only you can read |
| `o` | After a question, your browser opens the form for a new issue on GitHub, with the report in the address. A report that is too long for that is copied instead |
| `q` | Nothing |

With `o`, the report becomes public only when you submit the form. Your browser keeps the address in its history all the same, and other users of the computer can see it while the browser runs. **Everybody can read issues.**

To use the report in a script or to save it at once, add `> report.md`: then nothing is asked.

### What is in the report

- the version of cruisectl with the commit it was built from, if the build knew it. Changes that weren't committed don't show.
- the versions of your system and the programs that cruisectl uses. For these it starts `git`, `gh`, `bwrap`, `pandoc`, `claude`, `copilot`, `opencode`, `codex` and `agy`, if you have them, only with the question for their version.
- what your terminal says about itself, and how the engine and the database are
- from the settings: numbers, whether something is set, which agents you allow, whether your GitHub is github.com, and where its login comes from
- from the log: warnings and errors, each once, with when it last happened, how often, its place in the code, and the version of the engine if it was another one
- when and where in the code the window has crashed the last time

Names, addresses, paths, tokens and the texts of stories, code and agents are left out, and the keyring isn't asked. If a message on the screen helps to understand the problem, add it yourself.
