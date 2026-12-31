# Repos for agents

What you can set for a repo in which agents work, how the tests get what they need, and what agents and tests can reach.

## Settings of a repo

A repo can have these settings:

```toml
[[repos]]
path = "~/work/web"
agents = ["claude", "codex"] # who may see the code; with several folders of a repo, all have to allow it
agent = "claude" # the one of them that is chosen first when you start an agent; without it, or if it can't start, that is the first one that can
branch = "{type}/{key}-{title}" # the names of new branches, also for agents in a terminal; this is the usual one
plan_checks = true # settle how each acceptance criterion gets checked before a story is built, unless you choose otherwise for one
ask_before_push = true # look at the commits before anything is pushed
setup = "npm ci" # what has to be installed before the tests can run
setup_minutes = 15 # how long that may take, up to 120
copy_files = [".env.test"] # files that Git ignores and the tests need; see "Prepare a repo"
test = "npm test" # what has to pass before anything is committed
start = "npm run dev" # starts the app; with it, an agent tries the app
ready = "http://localhost:$CRUISECTL_PORT/health" # answers once the app is ready; leave it out if the app is no server
try_minutes = 20 # how long setting up, starting and trying the app may take together, from 5 to 120
memory_gb = 8 # how much memory an agent, the setup or the tests may take, with the app that an agent tries; without it, that depends on how much is free
copilot_review = "lite" # or "balanced"; Copilot reviews too, and each review can cost money, so it is off unless you set it
pr_title = "{type}: {title} ({key})" # without it, titles look like the ones that the repo has
pr_template = "docs/pr.md" # only if the repo has several templates or keeps it in an unusual place
public_story = true # tell about the story even if everybody can see the repo
story_key = true # false keeps the key of the story out of branches, commits and pull requests
review_column = "In Review" # the status or the column where stories wait for the team
most_lines = 400 # a change with more lines is too big for one pull request; 0 turns this off
```

Other pages say more about [`plan_checks`](agents.md#the-check-the-plan-and-the-build), [`start`, `ready` and `try_minutes`](try-the-app.md), [`memory_gb`](agents.md#memory), [`public_story` and `story_key`](agent-pull-requests.md#what-the-pull-request-says-about-the-story), and [`review_column`](pull-requests.md#from-a-branch-to-a-merge).

For `{type}` in `branch`, bugs get `fix`, and most others `feat`. If the repo only takes lowercase names, write `{key:lower}` instead of `{key}`. A title that is too long is cut at a word.

`most_lines` counts the added and the removed lines. Files whose names say that a program has written them don't count: lock files such as `Cargo.lock`, everything that ends with `.min.js`, `.min.css` or `.snap`, and what is in a folder `__snapshots__`. Without `most_lines`, or if your settings can't be read, more than 400 lines are too many. If you have the repo in several folders, the smallest number that you set counts, and `0` only if no folder has another one.

If you have a repo in several folders, `branch`, `setup`, `setup_minutes`, `copy_files`, `test`, `start`, `ready`, `try_minutes`, `memory_gb`, `tools`, `package_servers`, `local_port`, `localhost_on_macos`, `pr_title` and `pr_template` count from the folder with the project of the story in `jira_projects`, or else from the first one. If the folder with that project is missing, for example because its disk isn't connected, nothing goes on with the settings of another one: cruisectl says which folder is missing. For that, give each of these folders `github`: without it, one that is missing doesn't count. Agents, a review by Copilot and `public_story` count only if all of these folders allow them, and one `ask_before_push` or `story_key = false` is enough. Checks are planned unless all of them have `plan_checks = false`. An `agent` counts for all of them. If they name different ones, none is preferred, and cruisectl says so before you start an agent. The branches and work folders of all its stories belong to the first one.

## Prepare a repo

`setup` is a command that installs what the tests need, such as packages. It runs in the same sandbox as the tests and with the same programs and servers, so allow the servers that it needs as the next section says. It runs:

- In the copy for each run of the tests. If it fails or takes longer than `setup_minutes`, the tests don't run, and that counts like a failed test, unless the memory ran out.
- In the work folder, before an agent that you start with `s` in a terminal. The form names the command and the files first, and nothing else runs or is copied, also if you change the settings meanwhile. If the setup fails, no agent starts and you see what it wrote. There it runs only once, until you change the command or one of the files.
- In the same way before an agent goes on with `r`, if the setup has to run again. If the command or a file is new for that folder, or a file that looked harmless may hold a secret by now, the agent doesn't go on, and you start one with `s` to see them first.
- In the work folder of a story that you hand over, before an agent works there, also if you take the story over before that and hand it back. The form names the command and the files too, and if one of them has changed since you opened it, nothing begins. After that, the story can wait for others, and your settings and files at the time of the setup count. If a file may hold a secret by then and the form didn't say so, nothing is copied and cruisectl asks you. `a` goes on with it. If the setup fails, cruisectl asks you too. The Agent tab shows what it wrote, and `a` runs it again.

If your settings have no `setup` for a repo, the form can suggest one. cruisectl asks GitHub for two things on the main branch:

- `postCreateCommand` in `.devcontainer/devcontainer.json` or `.devcontainer.json`
- a file with exact versions for npm, pnpm, Yarn 1, Bun, uv or Composer, such as `package-lock.json`. If there are such files for several tools, it suggests nothing.

Others with access to the repo can change these files, so **nothing of them runs until you choose it**. In the row "Setup", `→` or a click changes the answer:

- **none**: the agent starts without it, and the next form asks again.
- **as the file suggests**: the form shows the whole command. When you start the agent, cruisectl writes it as `setup` into your settings, and from then on it runs wherever a `setup` runs, so for all stories of the repo. If the repo suggests another command later, yours stays until you choose the new one.
- **suggest none for this repo again**: to change your mind, write a `setup` yourself.

A setup can only download packages from the servers that you name as `package_servers`, and by default there are none. The form tells you if they are missing. Name them first, because a setup that fails counts like a failed test, also for stories that an agent works on already.

Your choice is for the command, not for what it calls: if it runs a script of the repo or of a package, that script can change later without a question.

A `setup` that you have written yourself always counts, and nothing is suggested in its place. cruisectl suggests nothing for Cargo, Go, Poetry, Bundler and newer versions of Yarn, because their packages are usually in the home folder, and the one of the sandbox is gone after the setup.

A `setup` has to work a second time too. The first line that fails ends it. In the work folder it may only leave files that Git ignores. If it changes others, cruisectl names them and waits until you have undone that, because they would get into the pull request. If changes in a file are gone since a setup ran, cruisectl names the file at each start, until an agent has worked there and its notes in `:agents` say it. For a story that you handed over, the steps on the Agent tab say it.

While a setup runs, nobody else can start an agent for that story or on its branch. Closing the form doesn't stop it. For a story that you handed over, you end it when you pause, take over or drop the story. For an agent in a terminal, only `cruisectl stop` ends it before `setup_minutes` are over. That doesn't ask because of a setup, and it ends everything else that runs too.

If you drop a story and hand it over again, its old work folder goes to the trash, where it stays for at least two weeks. [`:saved`](work-folders.md#saved-work) lists it. If there are changes or files that Git ignores in it, cruisectl asks you first. Folders that only the setup has made, such as `node_modules`, and copies that nobody has changed don't count. So keep nothing of your own in such a folder. If a setup had undone changes in the old work folder and cruisectl couldn't tell you yet, it does so in the new one.

An agent in a terminal whose branch begins again because the main branch has moved on gets a new folder too, and the old one goes to the trash in the same way. cruisectl doesn't ask there: if there are changes or files that Git ignores, the old folder just stays.

`copy_files` are files of your repo folder that Git ignores, such as the settings for tests. Name each one with its path in the repo. They are copied before the setup, as they are in your folder at that moment. cruisectl copies only what you name, and refuses:

- a file that Git doesn't ignore on the main branch or in the work folder. cruisectl tells you which of the two. A rule on the main branch only counts once you have pushed it
- a file that isn't there, one with more than 5 MB, a link that leads out of the folder, or a file with rules for Git, such as `.gitignore`

**Agents can read these files**, apart from the second one while it reads the plan and reviews the change. If your settings have a `start`, it can read them when it [tries the app](try-the-app.md). They write the tests and see what those print. cruisectl also keeps what the last run of the setup or the tests has printed, in its data folder. The tests could also send them to every server that you have allowed. So name only files with made-up values or logins for tests, never one with a login that matters.

cruisectl never commits or pushes one of these files, and you can't allow it by mistake. With Git, outside of cruisectl, you still can. cruisectl knows them by their path and their content, so there are copies that it can't recognize:

- a value from the file inside another text
- a copy that was changed first and then moved
- a file with less than 16 bytes at another path
- a copy in another encoding at another path

Each story has a name and a port of its own, so that two stories don't get in each other's way, for example with their databases. Agents, tests and the setup find them in the variables `CRUISECTL_STORY` and `CRUISECTL_PORT`. The name can be part of the name of a database. The database stays between the runs, also when you drop the story and begin it anew, so begin with an empty one each time:

```toml
[[repos]]
path = "~/work/web"
setup = '''
dropdb --if-exists "test_$CRUISECTL_STORY"
createdb "test_$CRUISECTL_STORY"
'''
```

The port is one that no other story of this profile has, but cruisectl doesn't look whether another program uses it.

### What your repos lack

`:repos` checks each repo of your settings: whether the sandbox works, whether there is a guide for agents such as `AGENTS.md`, whether your settings name a `setup` and a `test`, whether the tests pass on the main branch before an agent has changed anything, and whether GitHub protects that branch and asks for checks. `Enter` opens a repo and says for each point why it matters and what to do. What cruisectl couldn't read is marked as "Not read", because it may be missing too.

A repo is "Ready" only if the tests have passed on the newest commit of the main branch, with your settings of now. After a new commit or a changed setting, the last result is marked as "Old", and you can run the tests again. Without an answer from GitHub, it is "Maybe old".

- `r` runs the setup and the tests once, in the sandbox and in a new copy of the main branch. That works as it does for a story, also with your `copy_files`. No agent takes part. It goes on after you close cruisectl, only one repo is tested at a time, and `x` stops it.
- `w` or `:new` on a missing guide opens the form for a new story that asks for one, already filled in. Nothing is created before you save it. If your stories are issues on GitHub, it goes into that repo, as long as `[issues]` names it. Then give the story to an agent as usual with `s`: [the form begins with the repo in its title](agent-in-a-terminal.md#before-the-start). You read the guide in its pull request before you merge it.
- `y` copies the line for your settings that a point suggests, or the end of what the last run wrote.
- `o` opens the repo on GitHub, or the page with its rules if the cursor is on one of these points. Changing them takes admin rights.
- `R` asks GitHub again. Otherwise an answer counts for five minutes.

Without a working sandbox, no agent starts. No other gap keeps one from starting. If the repo that you choose there has a gap, or its tests didn't pass in the last run, the form before the start says so. cruisectl changes nothing in a repo or on GitHub by itself.

## What agents and tests can reach

An agent, and the tests that it runs, get a network of their own. Your other programs, your local network and the rest of the internet are not in it. An agent reaches only the service of its AI, or its model on this computer, and tests reach only the servers that they start themselves. If those listen at a Unix socket, that needs Linux 7.1 or newer, see [Unix sockets](#unix-sockets). If something else was needed, cruisectl names it. With Codex, that is always `raw.githubusercontent.com`: it looks for news there at each start, and works without them.

They also have temporary folders of their own. `TMPDIR` is `/tmp/own`. On your disk, that is a folder of its own in `~/.local/share/cruisectl/<profile>/agent-temp/`, and it is deleted once the agent or the tests have ended. So if an agent says that it has put a file for you into `/tmp/own`, ask it to put that into the work folder. The rest of `/tmp`, and `/var/tmp`, are empty at first and in memory, with at most 2 GiB each.

You can allow more for each repo:

```toml
[[repos]]
path = "~/work/web"
package_servers = ["registry.npmjs.org"] # for agents that change files, and for tests
local_port = 5432 # a port of this computer, for tests
localhost_on_macos = true # only for macOS: opens all servers on your Mac to agents and tests
```

On Linux, `localhost` in the sandbox is always its own, and the last line changes nothing. [On macOS](macos.md#agents), there is only one, so read there first what that opens.

**Every service that can be reached can still receive data**, a server on this list and also the service of the AI. Whatever an agent or a test can read, such as your code, it could send there, even to the account of somebody else. So name only servers that you trust.

An agent can't use the local port itself, but it writes the tests, and those can. One that [tries the app](try-the-app.md) reaches it like the app. So name no port behind which something important lies.

The connections go straight to the internet and don't use your own proxy.

The settings that a company has put on this computer for all users, in `/etc/claude-code`, `/etc/opencode`, `/etc/codex`, `/etc/antigravity` or `/etc/github-copilot`, count for agents too. If they can allow or start more than cruisectl does, such as a hook, a server or a plugin, no agent starts with that program, and the message names the setting and the file. Settings that only forbid more stop nothing, apart from a few that agents can't work with, such as Claude Code's own sandbox: it can't start inside the one of cruisectl. Antigravity CLI and GitHub Copilot CLI don't take these settings in the sandbox, so with them an agent only starts if there are none. When you hand over a story, cruisectl looks at this first, also for the program that reviews. On macOS, the settings for Claude Code are in `/Library/Application Support/ClaudeCode` or in a configuration profile.

Codex doesn't write or check stories either (`:ai`, `:improve` and `:ready`) if the files in `/etc/codex` could give it more than cruisectl allows, such as a server or a web search. Hooks don't stop it, and you read about them before you agree. On macOS, a configuration profile for Codex always stops it, because cruisectl can't read what it allows.

A company can also set this in its account at Claude. Claude Code gets that only when it starts, so cruisectl can't look at it first. Hooks and rules from there count for agents, also if they allow more. The sandbox holds in any case.

### Unix sockets

Some tests start a server that listens at a file instead of a port, such as a database. Agents and tests can only do that with **Linux 7.1 or newer** (`uname -r` shows yours). From then on, Linux itself can keep the sockets of your other programs out of their reach, such as those of Docker, your keyring and your SSH keys. On an older Linux, they can't use any, and a test that needs one fails with "Address family not supported by protocol". When cruisectl runs the tests and they fail with these words, it says that a socket may be the reason. An agent that runs them itself sees only the words. If it works by itself, cruisectl has told it that they say nothing about the code. In a terminal, tell it yourself. If you can't update Linux, let the tests use a port, or leave out those that need a socket.

If your Linux is new enough and cruisectl still says so, there are three other reasons:

- **Landlock is off.** This part of Linux keeps the sockets apart, and most distributions switch it on. Look for `landlock` in `/sys/kernel/security/lsm`.
- **cruisectl itself can't start in the sandbox,** because it needs files that aren't shown there. That happens with the Nix package on another distribution. The log of the engine then has the line "a sandbox got no Unix sockets" with the reason.
- **It was about something else.** A test that wants the address `::1` on a computer without IPv6 fails with the same words.

The other way round, a program of yours can reach a socket that an agent made in its work folder. The agent can also delete a socket of yours there and put its own in that place, and then your program talks to the agent. So keep no sockets of your own in its work folder.
