# Agents that work by themselves

An agent takes a story, plans and builds it, and opens a draft pull request. A second agent reviews the change. You decide whether it goes to your team: agents never merge.

You can also [work with an agent in a terminal](agent-in-a-terminal.md). On macOS, [only Claude Code](macos.md#agents) can be an agent so far.

## Hand over a story

Nothing begins by itself. An agent works on a story only after you hand it over:

1. Press `s` on the story.
2. At `Works`, choose that the agent works by itself.
3. If you like, tell the agent something of your own, in at most 10,000 characters.
4. Look at the rest of the form. It names the agent that reviews the change, and shows how far the work goes before cruisectl asks you.

What you write there also comes along if you change between a terminal and working by itself, unless you have written something for both.

## What happens then

1. cruisectl checks [whether the story is ready](#is-the-story-ready).
2. An agent [plans and builds it](#the-plan-and-the-build).
3. cruisectl [runs your tests](#the-tests) and commits the change once they pass.
4. It opens [a draft pull request](agent-pull-requests.md).
5. The change is [checked and reviewed](agent-checks.md), and the agent fixes what is found.
6. If you have set it up, an agent [tries the app](try-the-app.md).
7. You [send the pull request to your team](follow-agents.md#send-it-to-the-team), or tell the agent what to change.

`:queue` lists the stories and shows which one needs you. [Follow the agents](follow-agents.md) says how to answer them and take their work over.

## Limits

These are the values that count if you set none:

```toml
[loop]
agents = 2 # how many work at the same time, for each profile
waiting_prs = 2 # no other story begins while so many pull requests that agents built wait for the team
minutes = 60 # for one step of an agent
turns = 200 # also for one step
hours = 4 # for all steps of a story together
dollars = 20 # for a story, as far as the agent tells its price
million_tokens = 30 # for the parts of a story without a price
```

`million_tokens` takes the place of `dollars` for steps without a price:

- those of Codex and Antigravity CLI, which don't say what they cost
- those of GitHub Copilot CLI, if your plan has no AI credits
- those of any agent that ended before it could tell its price

All tokens that go through a model count, also those that it reads again from a cache. They cost less, so the same number can mean very different prices. cruisectl looks at `million_tokens` between two steps, so the last step can go beyond it. If you go on then, the agents get as many again from there.

An agent gets no more time and money than what is left for the story. If one breaks off without telling what it has cost, `dollars` can't count that, so cruisectl asks you before it tries again. It doesn't ask if the engine was stopped or has crashed meanwhile.

How much memory agents may take is on [a page of its own](memory.md). Without systemd, nothing limits it.

## Is the story ready?

A story is ready if it is clear enough, has criteria that can be tested, and is small enough for one pull request. cruisectl first looks for what it can tell by itself, such as missing criteria, which costs nothing. Then an agent reads the story with its comments, the names of its files and its linked stories, and looks at the code. It can't change anything, and it doesn't get what you told the agent.

If the story isn't ready, or if nobody can tell, cruisectl shows the reason and the open questions. You can:

- answer the agent. Whoever plans the story gets the questions with your answer.
- change the story and check it again
- go on anyway. Then only a change of the story itself brings the question back.

The check counts for the time and money of the story and gets a quarter of both at most. If that isn't enough, cruisectl asks you.

The result is kept until something about the story changes, also a comment, a file or a linked story. Until then, handing it over to the same repo again costs nothing. If the text of a ready story changes before it is planned, it is checked again. If an agent couldn't finish the check, you can repeat it, which costs something each time.

The check also names the files that matter for the story, so that the next agents don't search the whole repo again. This list no longer counts once the story or the commit has changed.

## The plan and the build

An agent reads the code, writes a plan and then builds the story. If it can't go on without you, it asks. If it stops without having changed a file or said what it needs, cruisectl sends it on once, in the same conversation. After that, cruisectl asks you.

What the agent gets:

- the story, but not its comments or attachments
- the files `CLAUDE.md`, `GEMINI.md` and `AGENTS.md` from the main branch of the repo
- what you told it when you handed the story over, for the plan, the build and each repair. It counts more than the story where the two differ.

The second agent, which reviews the change, gets neither the comments and attachments nor what you told the first one. It judges by the story.

Before each step, cruisectl reads the story again and looks whether your settings still allow the agent. If the story has changed, the agent hears that, and also that its plan is older.

## Planned checks

If a story has two or more acceptance criteria, the plan also says how each of them can be checked: with a test, with a run of a pipeline, or by somebody who looks at it in the app.

Before anything is built, the second agent reads these checks once and says why one isn't enough. It can only read. The first agent then takes another check, which nobody reads again, or keeps its own and says why. If the plan has no check for a criterion, the others still count.

If something is still open, cruisectl asks you once and shows what each of the two says:

- Go on to take the checks of the agent that builds.
- Or say what you want instead. The agent makes a check of your words, and nobody discusses it again. It has to keep the checks that you don't mention.

If criteria are added or changed in Jira before the build begins, the story is planned once more and they get a check too. After that, a new criterion gets none by itself.

Reading the checks counts for the time and money of the story. If one of the two agents fails at it, you can have it done again, or go on and decide about the checks yourself. If the agent lacks its login, has reached its usage limit or gets no answer from its service, going on tries it again.

For a small story, this can take longer than it helps. Choose `by itself, without planned checks` at `Works` then. With `plan_checks = false` for a repo, the form begins without them.

## The tests

After the build, cruisectl runs your `test` command. If the tests pass, it commits the change with a message of its own. Without a `test` command, nobody tests the files, and the story goes on without it.

The tests run in a copy with only what a commit would have:

- Files that Git ignores aren't there, such as installed packages or the output of a build. [Prepare a repo](repos.md#prepare-a-repo) says how the tests get what they need.
- Submodules are empty.
- The copy has a Git folder of its own, in which all files are staged. What tests commit there is never pushed.

**All changes in the work folder are committed, also your own,** except for files that Git ignores. If the agent commits by itself, only its files count, not its commits.

### When the tests fail

The agent gets their output and repairs the code. After the third failed run in a row, cruisectl asks you.

If the reason isn't in the code, such as a program that is missing or a server that isn't allowed, the agent is told to change nothing and to say what is missing, and cruisectl asks you. Install or allow it and go on: the tests run again before another agent gets to work.

### Programs in your home folder

Tests and agents, also those in a terminal, don't see your home folder. Name the folders of programs that are installed there, such as `cargo` from rustup or `node` from nvm:

```toml
[[repos]]
path = "~/work/web"
tools = ["~/.cargo/bin", "~/.rustup"] # or "~/.nvm/versions/node/v22.12.0"
```

They can read these folders and run what is in there, but change nothing. Programs of the whole system need no setting.

- **Name only folders with programs.** Whatever is in there can also reach the service of the AI. cruisectl refuses folders that are known to hold logins, such as `~/.cargo` or `~/.ssh`, but it doesn't know all of them.
- If a folder is a `bin` folder or has one, its programs come before those of the system. A folder that is in your `PATH` already keeps its place there.
- If a folder has links to programs elsewhere, as `~/.local/bin` often does, name the folder to which they lead as well.

### Something in a Git stash

If the agent leaves something in a Git stash, cruisectl asks you once. Go on without it, or get it first. In the work folder of the story, run:

```
git fetch <folder> refs/stash
git stash apply FETCH_HEAD
```

`<folder>` is the newest one for this story in `git/old` of your data folder. Run no other Git command there: the agent could write the settings of that folder, and Git starts programs that they name.

## When settings change or the engine stops

Changes of the settings count within a minute. If they have a mistake or the file is gone, the last good ones stay. After a start, no work goes on before you have fixed them.

When the engine stops, the steps that run are ended, and the work goes on after the next start. Stories that wait to begin still do so then. cruisectl names all of them both times. Before a stop, it also says which stories only wait, for example for checks on GitHub: a stop cuts nothing of theirs short.

## When a story is over

30 days after a pull request is merged or you drop a story, cruisectl forgets the agent's work on it. The story in Jira, the branch and the pull request stay as they are. So does the work folder, unless [its pull request was merged](work-folders.md#finished-work-folders).

These stay in cruisectl's database:

- **The steps of the agent,** with its plan and its words
- **A short record of how it went,** without any text of the story or the agent: when it began and ended, the agent and its model, the known time and price, the rounds of fixes, why it stopped, and how much people still corrected. [`:numbers`](follow-agents.md#how-well-agents-get-on) counts these records.
- **What the review found in the code,** for [about a year](data-and-access.md#what-is-stored-and-where)
- **What agents noticed outside of their stories,** up to five notes of each step. [`:noticed`](follow-agents.md#what-agents-noticed) lists them.
- **The action log:** the agent, the story, the repo, the branch, the pull request and the day on which the work ended

The work stays on the list longer in these cases, until `x` takes it off:

- Something was only on your computer when it ended, such as files that nobody had committed. What you change in the folder by hand after the end doesn't count.
- You asked for something that no agent has done.
- cruisectl can't read all that it has saved about the work.
