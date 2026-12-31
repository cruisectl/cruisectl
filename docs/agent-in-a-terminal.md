# An agent in a terminal

`s` on a story starts an AI program in a terminal, which gets the story and works on it with you. It doesn't work for [issues on GitHub](github-issues.md). The program can be Claude Code, OpenCode, Codex or Antigravity CLI. GitHub Copilot CLI can only [build a story by itself](agents.md). [On macOS](macos.md#agents), agents start without a sandbox, and some of this page is different. On Linux, an agent needs the package `bubblewrap` in version 0.8 or newer. The settings of the repo have to allow it:

```toml
[[repos]]
path = "~/work/web"
jira_projects = ["PAY"] # these stories find this repo first
agents = ["claude"] # or "claude: opus" for a model, and "claude: opus#high" for how hard it thinks
```

If `agents` is missing or empty there, the form asks whether an agent may see the code of this repo. Choose one with `←` and `→`: the form says what it would see, who gets that, and what changes for your stories. `Ctrl+s` allows it and writes it into `agents`, in each folder of the repo, and the form goes on with that agent. Nothing starts until you press `Ctrl+s` once more. To take it back, take the agent out of `agents` again, in each folder of the repo. If the agent can't work on your computer, the form says why and changes nothing.

OpenCode needs version 2, the name of a model, and an API key or Ollama with a model on this computer. [OpenCode](agent-programs.md#opencode) says how to write that. In the terminal, it has only this one model, and you can't switch to another. Codex needs version 0.180.0 or newer, but below 1.0, and an API key of OpenAI; an account of ChatGPT doesn't work. Without a model, as in `"codex"`, it takes the newest one, which can change with an update and cost more; `"codex: gpt-6-sol"` avoids that. Antigravity CLI, as `"agy"`, needs version 1.6.6 or newer, but below 2.0, and an [API key of Google](https://aistudio.google.com/apikey); an account of Google doesn't work. `agy models` lists the names of its models. Without one, as in `"agy"`, it takes its own choice, which can change with an update and cost more.

An agent finds Codex if it was installed with OpenAI's own installer or with npm, Antigravity CLI if it was installed with Google's installer, and GitHub Copilot CLI if it was installed with GitHub's installer or with npm. If one of them or Node.js is in another place in your home folder, such as `~/.nvm/versions/node/v22.12.0`, name that folder [in `tools`](agents.md#the-tests).

To keep the code of a repo away from AI services, allow only a model on this computer, such as `agents = ["opencode: ollama/<model>"]`, and don't set `copilot_review`. The form before the start says who gets the code, and warns you if the model is too weak. If it says that no AI service gets the code, that holds for the whole story, also if you change your settings later: Copilot isn't asked, and cruisectl asks you before an agent with a service would get the code. The agent can still reach the servers in `package_servers`, and pull requests go to GitHub as always.

In the form you can also let the agent work by itself: it then plans, builds and tests the story, opens a draft pull request and asks you when it needs you. Read [how it works](agents.md) first. The rest of this page is about an agent in a terminal.

## Before the start

First you see the repo, the branch, the name and email address that the commits will carry, and what you tell the agent. It also gets some rules and the text of the story: `Enter` or `→` on that row shows them all. The form begins with the repo that has the project of the story in `jira_projects`. Only the story for a missing guide that [`:repos`](repos.md#what-your-repos-lack) makes begins with the repo in its title, and the form then says which one your settings have first. It stays with that one if you allow only models on this computer there and others in the repo of the title. It also stays where an agent has worked on the story already. If the folder of a repo is missing, for example because its disk isn't connected, the repo keeps its place and the form says so. No agent starts there, and you can choose another repo with `→`. If the repo has no `github` in your settings, the form shows the folder instead of its name. If the agent still needs a login or a key, or its conversation can't go on once it has ended, the form says so. Change the instructions as you like, also in your editor with `Ctrl+e`. The text of the story comes from Jira and can't be changed there. `Ctrl+s` starts the agent, and so does the last row. If the story, the branch or your settings changed meanwhile, nothing starts and you see the form again. `Esc` closes it and keeps your words until you close cruisectl.

If the story isn't where the work is on your board, it moves there once the agent has started. The form says so and lets you turn that off, and `u` undoes it. A story in the backlog stays there: the form says so, and why. After you move a story there yourself, the message offers **Start an agent**. It never starts an agent by itself.

If the repo has a `setup` or `copy_files` in your settings, the form names them, also which files may hold secrets. The setup runs before the agent starts and can take a while; you can close the form meanwhile. If it has no `setup`, the form may suggest a command from the repo, which only runs if you choose it. [Prepare a repo](repos.md#prepare-a-repo) says more.

If something in the repo makes it harder for agents, such as tests that fail before anything has changed, the form has a line **Check**. It never stops the start, only a missing sandbox does. `:repos` shows [what your repos lack](repos.md#what-your-repos-lack) and what to do.

## What it asks you

The agent works in a sandbox, in a folder and on a branch of its own. A new branch begins with the newest commit of the main branch; if there already is one for the story, the agent goes on with it. It asks you in its terminal before it changes files or runs commands. Claude Code doesn't ask for commands that only read, or for what its settings in the repo allow, so look at `.claude/settings.json` there if others can change it. OpenCode asks for every command until you answer "always", which counts until the agent ends. It gets no settings, plugins or MCP servers, neither yours nor those of the repo. If it wouldn't ask, the agent doesn't start. Codex first shows the folder: choose **Open restricted**. It then asks for every command and every change of a file. "Don't ask again" counts until the agent ends. If you say yes to a program that keeps running, such as a shell, the agent can type into it without another question. It also looks at pictures without asking. Codex gets no settings or MCP servers, and isn't told about skills, but you can still call one of the repo with `$` and its name. It doesn't start either if it wouldn't ask. Antigravity CLI asks for every command and every change of a file until you choose an answer that counts for longer, which it does until the agent ends. If you say yes to a program that keeps running, such as a shell, the agent can type into it without another question. It starts in an empty folder, and its commands run in the one of the story. So it gets no settings, hooks, plugins, MCP servers or skills, neither yours nor those of the repo, and no search on the web. It doesn't start either if it wouldn't ask. What an agent can reach, and when settings of a company stop it, is in [What agents and tests can reach](repos.md#what-agents-and-tests-can-reach).

If the main branch has moved on since the branch of a story began, the form says so. If the branch has nothing of its own, it begins again with the newest commit, and its old folder goes to the trash for at least two weeks. `:saved` lists it.

The first time, the agent needs a login of its own, unless its model runs on this computer. cruisectl then shows you the command for that, and `Ctrl+y` copies it.

In a terminal, Claude Code asks at each start whether you trust the folder, also when it goes on with an earlier conversation. cruisectl doesn't answer that for you: after a yes, commands in the settings of the repo run without a question, and the agent before can have changed those settings. The other questions of its first start don't come.

Claude Code usually signs commits and pull requests with a line about itself. Here it doesn't, unless the settings of the repo ask for it.

## Commits from before

An agent keeps its commits in a Git folder of its own, and the next agent for the story goes on with it. If that folder has something that isn't on the branch, for example commits that you took out with `git reset`, no agent starts. The form names these commits. `Ctrl+f` starts the agent with a fresh Git folder and without them. Two cases can't be told from new work of the agent, so there the commits come back: if you delete the branch and make it again, and once Git has forgotten that they were on the branch, after 30 days at the earliest.

To get the commits back instead, go to the work folder that the form names; a small window has no room for that, so make it larger. All that lies in the folder gets committed on the way. So look with `git status` first, and move away what doesn't belong in the repo, such as a file with a password. Then run these commands. If Git finds nothing to commit, go on with the merge.

```sh
git add --all
git commit -m agent
git merge refs/agent/head
```

The old Git folder goes to `git/old` in your [data folder](reference.md#files). It isn't deleted while it has commits, a stash or staged files that are nowhere else. cruisectl tells you once where it is: in the entry of the agent in `:agents`, or in the form if no agent could start. `:saved` lists it too. To get something from it, go to the work folder of the story. `git ls-remote <old folder>` lists what is there, `git fetch <old folder> <branch>` gets a branch as `FETCH_HEAD`, and `git fetch <old folder> refs/stash` gets the stash, for `git stash apply FETCH_HEAD`. Run no Git command inside of the old folder: the agent could write its settings, and Git starts programs that they name.

## While it works

- Read its files as much as you like, but don't commit or switch branches in its folder. If you do, cruisectl stops the agent, because its files would get mixed up.
- Only one agent works on a branch. A second one has to wait until the first one has ended.
- `:agents` lists it, also after you closed cruisectl.

## Notes for the agent

You can give it your notes on lines, all in one message, also before its work is in a pull request. Write them in the Changes tab with `c`, as for a review, and press `C` there or on the Agent tab of the story. `Space` or a click leaves a note out or takes it along, and `Ctrl+s` shows the message as the agent gets it. After your yes, the text stands in its terminal, behind anything that you had typed there, and it goes to the agent when you press `Enter`. That doesn't work while the agent asks you something: answer it first. Not every agent tells cruisectl when it asks, and it doesn't see whether the menu of a usage limit is open. The question says so then, and you have to look. An agent only gets notes on its own work folder and on pull requests in its own repo.

None of these notes gets to GitHub, neither now nor with a later review. cruisectl can't see what the agent makes of them, so they stay in the list of `C` as "given". If the change of the pull request shows it, the list also says whether their lines are the same, may have changed or aren't in the change any more. Take one along to give it again, or delete it with `x`.

## After its end

After its end, its commits get onto the branch in that folder. Files that it didn't commit stay there too, and the next agent for the story goes on with them. If you both made commits, nothing is merged; the entry in `:agents` tells you the commands for it. They first commit all that lies in the folder, because the files of the agent are there already and Git would refuse to merge over them. So look with `git status` first, and move away what doesn't belong in the repo, such as a file with a password: the next push takes everything along, and what was committed once stays in the history even if a later commit deletes it. If Git then finds nothing to commit, go on with the merge. An entry with **note** has something to say: select it, or open it. cruisectl pushes nothing before you say so.

## Push its branch

`p` on an agent that has ended pushes its branch, but first you see what that sends. cruisectl takes over the last commits of the agent, fetches from GitHub, and looks for the logins of your agents, for the pictures of [trials](try-the-app.md) that it still has and for [weakened checks](agent-checks.md#weakened-checks). The page then shows:

1. Each check that is weaker on the branch than on the main branch, with the text before and after. A later push of the same branch names them again. It can't find everything, so look at the tests yourself too.
2. The titles of the newest commits that go to GitHub, and how many there are.
3. How many files have changes that are in no commit. They stay in the work folder.

Read it to its end, with `PgDn`. If no check is weaker, `y` pushes. Otherwise press `a`, write why that is fine, in at most 300 characters, and push with `Ctrl+s`. Your reason stays on this computer, with the agent in `:agents`. The pull request says nothing about it or about the weakened checks, so tell your team yourself.

If the connection breaks while GitHub gets the commits, nobody knows whether they arrived. The agent in `:agents` says so then and keeps your reason. Press `p` again: if GitHub has them, the note and the log say that they were pushed. If not, you can send them again. The page then says that this brings them back if somebody has deleted them on GitHub in between. If cruisectl has seen there that they were deleted, it leaves that push to you.

Right before the push, cruisectl looks once more. If something else would go to GitHub by then, you see that first. If it can't tell for sure what it would send, it pushes nothing and says why. It never pushes the main branch and never with force. If GitHub has commits on the branch that yours lacks, merge them into yours first. Afterwards, open the pull request with `:pr` on the story. If you push with your own Git instead, nobody looks for weakened checks or logins.

## Stop it or go on

`x` in `:agents` stops an agent. The question before that says how many changes are not committed, where a new folder counts as one, and how many commits aren't pushed. If GitHub doesn't answer within a few seconds, what cruisectl last heard from it counts. They stay in the work folder. Files that Git ignores don't count, and nobody looks into submodules or further worktrees; the question says if there are any. Only the temporary folder of the agent is deleted at its end, so what it has put there is gone. If cruisectl can't find out what is open, it says so.

`r` on an agent of Claude Code that has ended goes on with its conversation, in the same folder. That also works after a restart of the computer. The agent is told nothing new, so write in its terminal what it should do next. It starts with the model that your settings name now, and only if they still allow it for the repo. The others can't go on, and of a conversation with Codex or Antigravity CLI nothing is kept. Start a new agent for the story instead, which finds the files as they are.

## Usage limits

Claude Code tells cruisectl when it has reached a usage limit. You then see its own words in `:agents` and in the story, often with the time when the limit ends. In its terminal, Claude Code shows a menu once for each limit. There you can choose **Wait here, then continue automatically** to let it go on by itself just this once. cruisectl doesn't notice that choice, so the story stays in **Needs you**. Or close the menu, and tell the agent to go on once the limit is over. `/rate-limit-options` opens the menu again.

Claude Code can also always go on by itself, for limits of your claude.ai plan that end within a day. If you want that, put this at the top of your settings file. It counts for agents that you start or go on with after that, and needs Claude Code 2.1.234 or newer:

```toml
continue_after_limit = true
```

While such an agent waits, its story isn't in **Needs you**. It comes back there if the agent needs you after all:

- You typed in its terminal, which can end the wait.
- It reached the limit again after it went on three times by itself.
- Your computer slept while the limit ended. Then press `Enter` in its terminal.
- The limit is only for one kind of model, such as Opus. Claude Code doesn't always wait for those.
- cruisectl has heard nothing for more than a day.

cruisectl can't tell when OpenCode, Codex or Antigravity CLI has reached a usage limit, so it can look quiet or stalled then. So does Claude Code if its hooks are off, through your company or through `disableAllHooks` in your settings or those of the repo.
