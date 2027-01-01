# Repos for agents

How the tests get what they need, what your repos lack, and what agents and tests can reach. [Settings](settings.md#repos) lists all that you can set for a repo.

## Prepare a repo

Agents and tests run in a sandbox, in a new copy of your repo. So packages and local files are missing there at first:

```toml
[[repos]]
path = "~/work/web"
setup = "npm ci" # installs what the tests need
test = "npm test"
package_servers = ["registry.npmjs.org"] # where the setup may download from
copy_files = [".env.test"] # files that Git ignores and the tests need
```

`:repos` shows [what your repos lack](#what-your-repos-lack).

### The setup

`setup` runs in the same sandbox as the tests and with the same programs and servers. It can only download packages from [the servers that you name](#what-agents-and-tests-can-reach), and by default there are none.

It has to work a second time too, and the first line that fails ends it. In the work folder it may only leave files that Git ignores. If it changes others, cruisectl names them and waits until you have undone that, because they would get into the pull request.

| When it runs | If it fails |
|---|---|
| In the copy for each run of the tests | The tests don't run, and that counts like a failed test, unless the memory ran out. The same goes if it takes longer than `setup_minutes` |
| In the work folder, before an agent that you start in a terminal with `s`, or go on with by `r` | No agent starts, and you see what it wrote |
| In the work folder of a story that you hand over, before an agent works there | cruisectl asks you. The Agent tab shows what it wrote, and `a` runs it again |

In a work folder it runs only once, until you change the command or one of the files in `copy_files`.

**The form before the start names the command and the files,** and nothing else runs or is copied:

- With `s`, that holds also if you change the settings meanwhile.
- With `r`, the agent doesn't go on if the command or a file is new for that folder, or a file that looked harmless may hold a secret by now. Start one with `s` to see them first.
- For a story that you hand over, nothing begins if one of them has changed since you opened the form. After that, the story can wait for others, and your settings and files at the time of the setup count. If a file may hold a secret by then and the form didn't say so, nothing is copied and cruisectl asks you. `a` goes on with it.

**To stop a setup,** pause, take over or drop the story if you handed it over. For an agent in a terminal, only `cruisectl stop` ends it before `setup_minutes` are over. That doesn't ask because of a setup, and it ends everything else that runs too. Closing the form doesn't stop it. While it runs, nobody else can start an agent for that story or on its branch.

**If changes in a file are gone since a setup ran,** cruisectl names the file: in the form at each start, until an agent has worked there and its notes in `:agents` say it, or in the steps on the Agent tab.

### A setup that the repo suggests

If your settings have no `setup` for a repo, the form can suggest one. cruisectl asks GitHub for two things on the main branch:

- `postCreateCommand` in `.devcontainer/devcontainer.json` or `.devcontainer.json`
- a file with exact versions for npm, pnpm, Yarn 1, Bun, uv or Composer, such as `package-lock.json`. If there are such files for several tools, it suggests nothing.

Others with access to the repo can change these files, so **nothing of them runs until you choose it**. In the row "Setup", `→` or a click changes the answer:

- **none**: the agent starts without it, and the next form asks again.
- **as the file suggests**: the form shows the whole command. When you start the agent, cruisectl writes it as `setup` into your settings, and from then on it runs wherever a `setup` runs, so for all stories of the repo. If the repo suggests another command later, yours stays until you choose the new one.
- **suggest none for this repo again**: to change your mind, write a `setup` yourself.

Your choice is for the command, not for what it calls: if it runs a script of the repo or of a package, that script can change later without a question.

The form tells you if servers are missing in `package_servers`. Name them first, because a setup that fails counts like a failed test, also for stories that an agent works on already.

cruisectl suggests nothing for Cargo, Go, Poetry, Bundler and newer versions of Yarn, because their packages are usually in the home folder, and the one of the sandbox is gone after the setup.

### Files that Git ignores

`copy_files` names files of your repo folder that Git ignores, such as the settings for tests, each with its path in the repo. They are copied before the setup, as they are in your folder at that moment.

**Agents can read these files**, apart from the second one while it reads the plan and reviews the change. They write the tests and see what those print, and the tests could send the files to every server that you have allowed. An agent that [tries the app](try-the-app.md) can read them too. So name only files with made-up values or logins for tests, never one with a login that matters. cruisectl also keeps what the last run of the setup or the tests has printed, in its data folder.

It copies only what you name, and refuses:

- a file that Git doesn't ignore on the main branch or in the work folder. cruisectl tells you which of the two. A rule on the main branch only counts once you have pushed it
- a file that isn't there, one with more than 5 MB, a link that leads out of the folder, or a file with rules for Git, such as `.gitignore`

cruisectl never commits or pushes one of these files, and you can't allow it by mistake. With Git, outside of cruisectl, you still can. cruisectl knows them by their path and their content, so there are copies that it can't recognize:

- a value from the file inside another text
- a copy that was changed first and then moved
- a file with less than 16 bytes at another path
- a copy in another encoding at another path

### A name and a port for each story

They keep two stories out of each other's way, for example with their databases. Agents, tests and the setup find them in the variables `CRUISECTL_STORY` and `CRUISECTL_PORT`. The name can be part of the name of a database. The database stays between the runs, also when you drop the story and begin it anew, so begin with an empty one each time:

```toml
[[repos]]
path = "~/work/web"
setup = '''
dropdb --if-exists "test_$CRUISECTL_STORY"
createdb "test_$CRUISECTL_STORY"
'''
```

The port is one that no other story of this profile has, but cruisectl doesn't look whether another program uses it.

### When a story gets a new work folder

If you drop a story and hand it over again, its old work folder goes to the trash, where it stays for at least two weeks. [`:saved`](work-folders.md#saved-work) lists it. If there are changes or files that Git ignores in it, cruisectl asks you first.

Folders that only the setup has made, such as `node_modules`, and copies that nobody has changed don't count. So keep nothing of your own in such a folder.

An agent in a terminal gets a new folder too if its branch [begins again](agent-in-a-terminal.md#before-the-start), because the main branch has moved on. cruisectl doesn't ask there: if there are changes or files that Git ignores, the old folder just stays.

## What your repos lack

`:repos` checks each repo of your settings:

- whether the sandbox works
- whether there is a guide for agents such as `AGENTS.md`
- whether your settings name a `setup` and a `test`
- whether the tests pass on the main branch before an agent has changed anything
- whether GitHub protects that branch and asks for checks

`Enter` opens a repo and says for each point why it matters and what to do. What cruisectl couldn't read is marked as "Not read", because it may be missing too. It changes nothing in a repo or on GitHub by itself.

| Key | What it does |
|---|---|
| `r` | Runs the setup and the tests once, in the sandbox and in a new copy of the main branch, also with your `copy_files`. No agent takes part. It goes on after you close cruisectl, and only one repo is tested at a time |
| `x` | Stops that run |
| `w` or `:new` on a missing guide | Opens the form for [a new story that asks for one](#a-story-for-a-missing-guide) |
| `y` | Copies the line for your settings that a point suggests, or the end of what the last run wrote |
| `o` | Opens the repo on GitHub, or the page with its rules if the cursor is on one of these points. Changing them takes admin rights |
| `R` | Asks GitHub again. Otherwise an answer counts for five minutes |

A repo is "Ready" only if the tests have passed on the newest commit of the main branch, with your settings of now. After a new commit or a changed setting, the last result is marked as "Old", and you can run the tests again. Without an answer from GitHub, it is "Maybe old".

Without a working sandbox, no agent starts. No other gap keeps one from starting, but the form before the start says so.

### A story for a missing guide

The form is already filled in, and nothing is created before you save it. If your stories are issues on GitHub, it goes into that repo, as long as `[issues]` names it. Then give the story to an agent as usual with `s`: [the form begins with the repo in its title](agent-in-a-terminal.md#before-the-start). You read the guide in its pull request before you merge it.

## What agents and tests can reach

An agent, and the tests that it runs, get a network of their own. Your other programs, your local network and the rest of the internet are not in it:

- **An agent** reaches only the service of its AI, or its model on this computer.
- **Tests** reach only the servers that they start themselves. If those listen at a Unix socket, that needs Linux 7.1 or newer, see [Unix sockets](#unix-sockets).

You can allow more for each repo:

```toml
[[repos]]
path = "~/work/web"
package_servers = ["registry.npmjs.org"] # for agents that change files, and for tests
local_port = 5432 # a port of this computer, for tests
localhost_on_macos = true # only for macOS: opens all servers on your Mac to agents and tests, and theirs to your network
```

On Linux, `localhost` in the sandbox is always its own, and the last line changes nothing. [On macOS](macos.md#agents), there is only one, so read there first what that opens.

**Every service that can be reached can still receive data**, a server on this list and also the service of the AI. Whatever an agent or a test can read, such as your code, it could send there, even to the account of somebody else. So name only servers that you trust.

**Name no port behind which something important lies.** An agent can't use the local port itself, but it writes the tests, and those can. One that [tries the app](try-the-app.md) reaches it like the app.

The connections go straight to the internet and don't use your own proxy. If something else was needed, cruisectl names it. With Codex, that is always `raw.githubusercontent.com`: it looks for news there at each start, and works without them.

### Temporary folders

Agents and tests have temporary folders of their own. `TMPDIR` is `/tmp/own`. On your disk, that is a folder in `~/.local/share/cruisectl/<profile>/agent-temp/`, and it is deleted once the agent or the tests have ended. So if an agent says that it has put a file for you into `/tmp/own`, ask it to put that into the work folder.

The rest of `/tmp`, and `/var/tmp`, are empty at first and in memory, with at most 2 GiB each.

### Settings of a company

The settings that a company has put on this computer for all users count for agents too. They are in `/etc/claude-code`, `/etc/opencode`, `/etc/codex`, `/etc/antigravity` or `/etc/github-copilot`. On macOS, those for Claude Code are in `/Library/Application Support/ClaudeCode` or in a configuration profile.

- **If they can allow or start more than cruisectl does,** such as a hook, a server or a plugin, no agent starts with that program. The message names the setting and the file.
- **If they only forbid more,** they stop nothing, apart from a few that agents can't work with, such as Claude Code's own sandbox: it can't start inside the one of cruisectl.
- **Antigravity CLI and GitHub Copilot CLI** don't take these settings in the sandbox, so with them an agent only starts if there are none.
- **Codex** doesn't write or check stories either (`:ai`, `:improve` and `:ready`) if these files could give it more than cruisectl allows, such as a server or a web search. Hooks don't stop it, and you read about them before you agree. On macOS, a configuration profile for Codex always stops it, because cruisectl can't read what it allows.

When you hand over a story, cruisectl looks at this first, also for the program that reviews.

A company can also set this in its account at Claude. Claude Code gets that only when it starts, so cruisectl can't look at it first. Hooks and rules from there count for agents, also if they allow more. The sandbox holds in any case.

### Unix sockets

Some tests start a server that listens at a file instead of a port, such as a database. Agents and tests can only do that with **Linux 7.1 or newer** (`uname -r` shows yours). From then on, Linux itself can keep the sockets of your other programs out of their reach, such as those of Docker, your keyring and your SSH keys.

On an older Linux, they can't use any, and a test that needs one fails with "Address family not supported by protocol". cruisectl then says that a socket may be the reason. If you can't update Linux, let the tests use a port, or leave out those that need a socket.

An agent that runs the tests itself sees only the words. If it works by itself, cruisectl has told it that they say nothing about the code. In a terminal, tell it yourself.

If your Linux is new enough and cruisectl still says so, there are three other reasons:

- **Landlock is off.** This part of Linux keeps the sockets apart, and most distributions switch it on. Look for `landlock` in `/sys/kernel/security/lsm`.
- **cruisectl itself can't start in the sandbox,** because it needs files that aren't shown there. That happens with the Nix package on another distribution. The log of the engine then has the line "a sandbox got no Unix sockets" with the reason.
- **It was about something else.** A test that wants the address `::1` on a computer without IPv6 fails with the same words.

**Keep no sockets of your own in the work folder of an agent.** A program of yours can reach a socket that an agent made there. The agent can also delete a socket of yours and put its own in that place, and then your program talks to the agent.
