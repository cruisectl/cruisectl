# An agent in a terminal

You work on a story together with an agent: it runs in a terminal, asks you before it changes something, and you push its branch.

An agent can also [build a story by itself](agents.md). None of this works for [issues on GitHub](github-issues.md).

## Start one

On Linux, you need the package `bubblewrap` in version 0.8 or newer, and Claude Code, OpenCode, Codex or Antigravity CLI. [On macOS](macos.md#agents), only Claude Code works. [Agents and their models](agent-programs.md) says which versions and logins they need. GitHub Copilot CLI only works by itself.

1. Allow the agent for the repo in your settings:

   ```toml
   [[repos]]
   path = "~/work/web"
   jira_projects = ["PAY"] # these stories find this repo first
   agents = ["claude"] # or "claude: opus" for a model, and "claude: opus#high" for how hard it thinks
   ```

2. Press `s` on the story. A form opens.
3. Look at the repo, the branch, the name and email address that the commits will carry, and what you tell the agent. Change the instructions as you like, also in your editor with `Ctrl+e`.
4. `Ctrl+s` starts the agent.

The first time, the agent needs a login of its own, unless its model runs on this computer. cruisectl shows you the command for that, and `Ctrl+y` copies it.

### If no agent is allowed yet

If `agents` is missing or empty, the form asks whether an agent may see the code of this repo. Choose one with `←` and `→`: the form says what it would see, who gets that, and what changes for your stories.

`Ctrl+s` allows it and writes it into `agents`, in each folder of the repo. Nothing starts until you press `Ctrl+s` once more. To take it back, take the agent out of `agents` again, in each folder of the repo.

### Keep the code on this computer

Allow only a model on this computer, such as `agents = ["opencode: ollama/<model>"]`, and don't set `copilot_review`. The form says who gets the code, and warns you if the model is too weak. The agent can still reach the servers in `package_servers`, and pull requests go to GitHub as always. [Only models on your computer](data-and-access.md#only-models-on-your-computer) has all of it.

## Before the start

- **What the agent gets:** your instructions, some rules and the text of the story. `Enter` or `→` on that row shows them all. The text of the story comes from Jira and can't be changed there.
- **The repo:** the form begins with the one that has the project of the story in `jira_projects`. You can choose another one with `→`. If its folder is missing, for example because its disk isn't connected, the form says so, and no agent starts there.
- **A story for a missing guide** that [`:repos`](repos.md#what-your-repos-lack) makes begins with the repo in its title. The form says which one your settings have first. It stays with that one if you allow only models on this computer there and others in the repo of the title, or if an agent has worked on the story already.
- **The branch:** a new one begins with the newest commit of the main branch. If there already is one for the story, the agent goes on with it. If the main branch has moved on since, the form says so. If the branch has nothing of its own, it begins again with the newest commit, and its old folder goes to the trash for at least two weeks. `:saved` lists it.
- **Setup and files:** if the repo has a `setup` or `copy_files`, the form names them, also which files may hold secrets. The setup runs before the agent starts, and you can close the form meanwhile. The form may also suggest a command from the repo, which only runs if you choose it. [Prepare a repo](repos.md#prepare-a-repo) says more.
- **The line Check:** something in the repo makes it harder for agents, such as tests that fail before anything has changed. It never stops the start, only a missing sandbox does.

If the story, the branch or your settings changed meanwhile, nothing starts and you see the form again. `Esc` closes it and keeps your words until you close cruisectl.

### Where the story goes

If the story isn't where the work is on your board, it moves there once the agent has started. The form says so and lets you turn that off, and `u` undoes it. A story in the backlog stays there. After you move a story there yourself, the message offers **Start an agent**. It never starts an agent by itself.

## What it asks you

The agent works in [a sandbox](repos.md#what-agents-and-tests-can-reach), in a folder and on a branch of its own. It asks you in its terminal before it changes files or runs commands. If it wouldn't ask, OpenCode, Codex and Antigravity CLI don't start.

| Program | When it asks |
|---|---|
| Claude Code | Before it changes files and runs commands. Not for commands that only read, or for what its settings in the repo allow, so look at `.claude/settings.json` there if others can change it |
| OpenCode | Before every command, until you answer "always". That counts until the agent ends |
| Codex | Before every command and every change of a file. "Don't ask again" counts until the agent ends. It looks at pictures without asking |
| Antigravity CLI | Before every command and every change of a file, until you choose an answer that counts for longer, at most until the agent ends |

If you say yes to a program that keeps running, such as a shell, Codex and Antigravity CLI can type into it without another question.

### Questions at the start

- **Claude Code** asks at each start whether you trust the folder, also when it goes on with an earlier conversation. cruisectl doesn't answer that for you: after a yes, commands in the settings of the repo run without a question, and the agent before can have changed those settings.
- **Codex** first shows the folder: choose **Open restricted**.

### Which settings they get

- **Claude Code** gets those of the repo. It usually signs commits and pull requests with a line about itself. Here it doesn't, unless the settings of the repo ask for it.
- **OpenCode** gets no settings, plugins or MCP servers, neither yours nor those of the repo. It has only the one model from your settings, and you can't switch to another.
- **Codex** gets no settings or MCP servers, and isn't told about skills, but you can still call one of the repo with `$` and its name.
- **Antigravity CLI** gets no settings, hooks, plugins, MCP servers or skills, neither yours nor those of the repo, and no search on the web. It starts in an empty folder, and its commands run in the one of the story.

[Settings of a company](repos.md#settings-of-a-company) can stop an agent.

## While it works

- Read its files as much as you like, but don't commit or switch branches in its folder. If you do, cruisectl stops the agent, because its files would get mixed up.
- Only one agent works on a branch. A second one has to wait until the first one has ended.
- `:agents` lists it, also after you closed cruisectl.

## Notes for the agent

You can give it your notes on lines, all in one message, also before its work is in a pull request:

1. Write them in the Changes tab with `c`, as for [a review](review.md#notes-for-an-agent).
2. Press `C` there or on the Agent tab of the story. `Space` or a click leaves a note out or takes it along.
3. `Ctrl+s` shows the message as the agent gets it.
4. After your yes, the text stands in its terminal, behind anything that you had typed there. Press `Enter` to send it.

That doesn't work while the agent asks you something: answer it first. Not every agent tells cruisectl when it asks, and it doesn't see whether the menu of a usage limit is open. The question says so then, and you have to look. An agent only gets notes on its own work folder and on pull requests in its own repo.

None of these notes gets to GitHub, neither now nor with a later review. cruisectl can't see what the agent makes of them, so they stay in the list of `C` as "given". If the change of the pull request shows it, the list also says whether their lines are the same, may have changed or aren't in the change any more. Take one along to give it again, or delete it with `x`.

## Usage limits

When Claude Code has reached a usage limit, you see its own words in `:agents` and in the story, often with the time when the limit ends. Its terminal shows a menu once for each limit:

- **Go on by itself this once:** choose **Wait here, then continue automatically**. cruisectl doesn't notice that choice, so the story stays in **Needs you**.
- **Go on later:** close the menu, and tell the agent to go on once the limit is over. `/rate-limit-options` opens the menu again.

cruisectl can't tell when OpenCode, Codex or Antigravity CLI has reached a usage limit, so it can look quiet or stalled then. So does Claude Code if its hooks are off, through your company or through `disableAllHooks` in your settings or those of the repo.

### Always go on by itself

Claude Code can do that for limits of your claude.ai plan that end within a day. It needs version 2.1.234 or newer. Put this at the top of your settings file. It counts for agents that you start or go on with after that:

```toml
continue_after_limit = true
```

While such an agent waits, its story isn't in **Needs you**. It comes back there if the agent needs you after all:

- You typed in its terminal, which can end the wait.
- It reached the limit again after it went on three times by itself.
- Your computer slept while the limit ended. Then press `Enter` in its terminal.
- The limit is only for one kind of model, such as Opus. Claude Code doesn't always wait for those.
- cruisectl has heard nothing for more than a day.

## After its end

Its commits get onto the branch in that folder. Files that it didn't commit stay there too, and the next agent for the story goes on with them. An entry with **note** in `:agents` has something to say: select it, or open it. cruisectl pushes nothing before you say so.

### If you both made commits

Nothing is merged, and the entry in `:agents` tells you the commands for it. They first commit all that lies in the folder, because the files of the agent are there already and Git would refuse to merge over them.

So look with `git status` first, and move away what doesn't belong in the repo, such as a file with a password: the next push takes everything along, and what was committed once stays in the history even if a later commit deletes it. If Git then finds nothing to commit, go on with the merge.

## Push its branch

`p` on an agent that has ended pushes its branch, but first you see what that sends. cruisectl takes over the last commits of the agent, fetches from GitHub, and looks for the logins of your agents, for the pictures of [trials](try-the-app.md) that it still has and for [weakened checks](agent-checks.md#weakened-checks). The page then shows:

1. Each check that is weaker on the branch than on the main branch, with the text before and after. A later push of the same branch names them again. It can't find everything, so look at the tests yourself too.
2. The titles of the newest commits that go to GitHub, and how many there are.
3. How many files have changes that are in no commit. They stay in the work folder.

Read it to its end, with `PgDn`. If no check is weaker, `y` pushes. Otherwise press `a`, write why that is fine, in at most 300 characters, and push with `Ctrl+s`. Your reason stays on this computer. The pull request says nothing about it or about the weakened checks, so tell your team yourself.

Afterwards, open the pull request with `:pr` on the story.

### What it never does

- It never pushes the main branch and never with force. If GitHub has commits on the branch that yours lacks, merge them into yours first.
- Right before the push, it looks once more. If something else would go to GitHub by then, you see that first. If it can't tell for sure what it would send, it pushes nothing and says why.
- If you push with your own Git instead, nobody looks for weakened checks or logins.

### If the connection breaks

Nobody knows then whether GitHub got the commits. The agent in `:agents` says so and keeps your reason. Press `p` again: if GitHub has them, the note and the log say that they were pushed. If not, you can send them again.

The page then says that this brings them back if somebody has deleted them on GitHub in between. If cruisectl has seen there that they were deleted, it leaves that push to you.

## Stop it or go on

**`x` in `:agents` stops an agent.** The question before that says how many changes are not committed and how many commits aren't pushed. They stay in the work folder. The temporary folder of the agent is deleted at its end, so what it has put there is gone.

- A new folder counts as one change. Files that Git ignores don't count.
- Nobody looks into submodules or further worktrees. The question says if there are any.
- If GitHub doesn't answer within a few seconds, what cruisectl last heard from it counts. If cruisectl can't find out what is open, it says so.

**`r` goes on with an ended agent of Claude Code,** with its conversation and in the same folder, also after a restart of the computer. The agent is told nothing new, so write in its terminal what it should do next. It starts with the model that your settings name now, and only if they still allow it for the repo.

The others can't go on, and of a conversation with Codex or Antigravity CLI nothing is kept. Start a new agent for the story instead, which finds the files as they are.

## Commits from before

An agent keeps its commits in a Git folder of its own, and the next agent for the story goes on with it. If that folder has something that isn't on the branch, for example commits that you took out with `git reset`, no agent starts, and the form names these commits.

**To go on without them,** press `Ctrl+f`. The agent starts with a fresh Git folder.

**To get them back,** go to the work folder that the form names. A small window has no room for that, so make it larger.

All that lies in the folder gets committed on the way. So look with `git status` first, and move away what doesn't belong in the repo, such as a file with a password. Then run these commands. If Git finds nothing to commit, go on with the merge.

```sh
git add --all
git commit -m agent
git merge refs/agent/head
```

In two cases, cruisectl can't tell old commits from new work of the agent, so they come back: if you delete the branch and make it again, and once Git has forgotten that they were on the branch, after 30 days at the earliest.

### The old Git folder

It goes to `git/old` in your [data folder](reference.md#files). It isn't deleted while it has commits, a stash or staged files that are nowhere else. cruisectl tells you once where it is, and `:saved` lists it too. To get something from it, go to the work folder of the story:

| Command | What it does |
|---|---|
| `git ls-remote <old folder>` | Lists what is there |
| `git fetch <old folder> <branch>` | Gets a branch as `FETCH_HEAD` |
| `git fetch <old folder> refs/stash` | Gets the stash, for `git stash apply FETCH_HEAD` |

Run no Git command inside of the old folder: the agent could write its settings, and Git starts programs that they name.
