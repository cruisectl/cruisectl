# Data and access

What cruisectl stores, what agents can reach, and what is sent to whom.

"Story" means an issue here, in Jira or on GitHub.

## In short

- cruisectl runs on your computer. It has no server of its own and sends no usage data.
- The tokens that you give cruisectl are in the keyring of your system. The rest is in files that only your user can open, but they aren't encrypted. That includes [the logins of agents](#logins-and-conversations-of-agents).
- No agent starts before you say so. Each one runs in [a sandbox](#what-agents-can-read-change-and-reach) and doesn't see your home folder, your tokens or your local network.
- What an agent reads goes to the service of its AI, and cruisectl can't take it back. You can use [only models on your computer](#only-models-on-your-computer) instead.
- cruisectl also uses an AI for [some commands](#what-an-ai-gets), such as `:ai`. Before the first time, it asks you and names the service.
- An agent that works by itself [pushes a branch and opens a draft pull request](#agents-that-work-by-themselves). It never merges.
- **A part of cruisectl, the engine, goes on in the background after you close the window.** It keeps asking Jira and GitHub until you run `cruisectl stop`.

## What is stored, and where

| What | Where |
|---|---|
| Your settings, with your Jira site and email, or the repos and the Project whose issues you see, but without tokens | `~/.config/cruisectl/<profile>.toml` |
| Your Jira token, and your GitHub token if you gave cruisectl one | The keyring of your system |
| Reports and slides that you save | Where you say, as a normal file that only you can read. No logout deletes it |
| Everything else | `~/.local/share/cruisectl/<profile>/` |
| The socket of the engine | `$XDG_RUNTIME_DIR/cruisectl/<profile>/` |

These are the places on Linux, and [macOS has others](macos.md#files). `<profile>` is `default`, unless you chose another one with `--profile`. The demo uses `demo`.

The data folder is open only to your user, but nothing in it is encrypted. It contains:

- `cruisectl.db`: [the database](#what-the-database-keeps).
- `logs`: the last seven log files. They can contain names, paths and error messages, but cruisectl removes the tokens it knows.
- `drafts`, `comments`, `edits`, `editing` and `editing-comments`: texts that aren't sent yet.
- `git`, `work`, `fixes`, `agents` and `trash`: [copies of your repos](#copies-of-your-repos), and the folders in which agents work.
- `agent-homes`: [the logins of agents and their conversations](#logins-and-conversations-of-agents).
- `read-only`: copies of files of pull requests that you opened in your editor. While the engine runs, it deletes them after about a day.
- `trials`: [pictures of your app](#pictures-of-your-app) that an agent took.
- `agent-temp` and `ai`: temporary files. If you use Copilot to write stories, its login can be in `ai/copilot`, or in your keyring.
- `last-crash.json`: when and where in its code the window of cruisectl crashed the last time, and its version. It has no text from Jira, GitHub or an agent, and is only for [`cruisectl bug-report`](problems.md#report-a-problem).
- `panes.json`: which panes you have open.
- `ai-consents.json`: which AI may get your texts.
- `ai-rejected.json`: titles that an AI suggested and you didn't want.
- `jira-not-now`: that you don't want to be asked about Jira at the start.
- `engine.lock` and `run`: what the engine needs to run.

### What the database keeps

- the board, pull requests and pipeline runs, as cruisectl last read them
- your notes on lines of code, reviews that you haven't sent, and how far you have looked at pull requests
- a log of every change you made and of what you asked an AI for, without the texts
- what an AI said about your stories and pull requests
- the end of what the last run of the setup and the tests from `:repos` has printed
- of agents that work by themselves: what they planned and said, what you told them, what the reviewer found, and what their last run of the tests and the setup has printed
- whether notifications are muted, and what you answered when a repo suggested a setup

**A record of the agents' work** stays, also after a logout. For each story, it has the key and your Jira site, the repo, the agent and its model, times, prices and why the work stopped. It also has what the agents noticed outside of their stories. You can delete that with `x` in `:noticed`, and it goes too when you make a story of it.

**Older and newer copies** can be beside the database. An upgrade can leave an older one. If you [go back to an older version](reference.md#updates), the newer database stays as `cruisectl.db.newer`. No logout deletes this newer one, so delete it yourself.

### Review comments

An AI can [suggest rules for a repo](pull-requests-with-ai.md#rules-that-an-ai-suggests) from old review comments. For that, the database keeps the comments about code that cruisectl read in a pull request for you, for an agent or for prepared answers, and who wrote or changed them. It also keeps:

- with a comment of a bot, the names of the pull request's author and of everybody who wrote there before, since a bot can repeat their words
- which stories each pull request has named that it read for this, also if it had no such comments
- what cruisectl's own reviewer found in the code, also when the agent's work is no longer on your list
- for which pull requests cruisectl said that your code goes to no AI service, and which others have named such a story. With it, it keeps the key of the story and the address of its Jira, since a story can get another key
- the last suggestions for each repo, those that you didn't want, and when cruisectl last looked by itself

The comments and findings are deleted after about a year. What is kept of a pull request goes once it has no comment or finding any more and cruisectl hasn't read it for about a year. The key of a story goes after about a year too, once nothing of any pull request is kept. An older copy of the database can still have all of this until you run `cruisectl logout github`.

`cruisectl logout github` deletes all of this at once, with two exceptions. The findings stay with an agent's work as long as it is on your list. They also stay in older copies of the database until you run `cruisectl logout jira`. The suggestions also go when somebody else logs in.

### Copies of your repos

- The folders in `fixes` are for a single comment on a pull request. They are deleted at once when nobody needs them any more.
- A work folder [goes to the trash](work-folders.md#finished-work-folders) a week after its pull request was merged, unless there is anything only in it.
- Work folders stay in the trash for at least two weeks. After that, cruisectl deletes them when the engine starts, unless something in them has changed or their repo isn't in your settings any more.

### Logins and conversations of agents

**The logins of agents are plain files, not entries in the keyring.** Beside each conversation, a file named `had-logins` has checksums of the logins it had, so that cruisectl can recognize them.

Each agent gets a copy of its login, which is deleted when the agent ends. The copy for Claude Code lacks the part that can renew the login. cruisectl takes nothing back from a copy, and stops an agent of Claude Code that puts another login there, or one that cruisectl can't read.

The conversations can contain your code and the output of commands. cruisectl keeps them so that you can go on with an ended agent of Claude Code, and doesn't delete them. Only of a program that it no longer supports, it deletes the logins and the conversations.

### Pictures of your app

An agent takes them while it [tries the app](try-the-app.md). They can show what your `copy_files` let the app show, so cruisectl sends them neither to GitHub nor to Jira, and refuses a commit or a push with one of these files. It can't recognize one that an agent has changed first.

If you open one, the program that your system uses for pictures gets it. They are deleted together with the work. From then on, cruisectl doesn't recognize a copy that is still on a branch.

## What agents can read, change and reach

Every agent runs in a sandbox. On Linux, that needs bubblewrap, and [on macOS](macos.md#agents), some of it is weaker. Without a working sandbox, no agent starts.

| | |
|---|---|
| **Reads** | [The story](#what-an-agent-gets-of-a-story). All files in its work folder, also those that Git ignores. The whole history of the repo with all branches, and the names and email addresses that your commits there carry. The programs of your system, some files in `/etc`, and the folders you name under `tools` |
| **Changes** | Its work folder, a Git folder of its own and its temporary files |
| **Reaches** | [The service of its AI](#the-services-of-agents), or one model of Ollama on your computer, and the servers you name under `package_servers`. On macOS, `localhost_on_macos` also [opens all servers on your Mac, and theirs to your network](macos.md#agents) |
| **Doesn't see** | The rest of your home folder, your SSH keys, your keyring, your Jira and GitHub tokens, the other programs that are running, their Unix sockets, such as the one of Docker, and your local network |

An agent can read its own login, because it needs it to work. cruisectl keeps its file tools away from it, but a command that the agent runs can still read it.

A shell that you open with `:shell` is your normal shell, without a sandbox. It can do what you can do.

### Agents in a terminal

They ask before they change files or run commands, with [some exceptions](agent-in-a-terminal.md#what-it-asks-you). Don't rely on these questions to protect your data: they help you to follow along. What limits an agent is the sandbox.

No agent gets your logins for Git. Its commits stay on your computer until you push them, with your own Git or with `p` in `:agents`. `p` fetches the branch and pushes it after your yes. Before that, it looks whether a login that any of your agents had is in there, or a picture of [your app](#pictures-of-your-app) that it still has. It stops if it finds one or can't tell.

### Agents that work by themselves

After you hand over a story, an agent works on it without asking before each command. Besides reading, cruisectl uses your logins only for this:

- **It moves the story** to where work in progress is on your board, as soon as you have handed it over. The form says so and lets you turn it off.
- **It pushes the agent's branch** with the login of your Git, never the main branch. With `ask_before_push = true` for the repo, you see the commits first. Before each commit and each push, it looks whether a login of the agents is in there, and stops if it finds one or can't tell.
- **It opens a pull request**, always as a draft, and keeps its own part of the text up to date. It changes the title at most once, and only if a check refuses it.
- **It starts some checks again**, such as those that GitHub cancelled or that never finished.
- **It asks Copilot on GitHub for a review** if you set `copilot_review`. With this request it only sends which pull request it is and how thorough the review should be. Copilot then reads the pull request at GitHub, where the rules of GitHub apply.

It never merges and never approves anything, asks no colleague for a review and answers no comment. Only you send a pull request to your team.

The pull request names your login on GitHub, the agent, and what the tests, the reviews and the agent say. If everybody can see the repo, it [leaves out the texts of the story](agent-pull-requests.md#what-the-pull-request-says-about-the-story), unless you set `public_story`. With `story_key = false`, it leaves out the key of the story too, in every repo.

### What an agent gets of a story

Every agent gets the story with the titles of its subtasks and linked stories and the names of its attachments, but not the text of its comments.

When agents work by themselves, more than one sees the code: one plans, builds and repairs, and another one reviews. The form names both before you start. They also get:

| For | What |
|---|---|
| Checking whether the story is ready | The comments of the story |
| Planning and building | What you wrote to the agent, your notes on lines that you give it, the command for the tests and what a failed run has printed |
| Finding the way in the repo | A list of files that matter for the story, if an agent before it has made one. It can say why each file matters, with words of yours. Whoever reviews the plan gets it too |
| Repairing a pull request | The same as for building, and the comments of AIs there with the answers of people, the comments of colleagues that you hand to the agent, what the reviewer and a trial of the app have found, with its pictures, and parts of the logs of failed checks |
| Reviewing the plan | The story, the plan and the planned checks, before anything is built. That happens if the story has several criteria, unless the form said that no checks are planned |
| Reviewing the pull request | Its title, text and changes, the result of the tests, what earlier reviews and AIs have found, and why the agent or you rejected some of it. Also the planned checks, with what was said against an earlier one. They can have words of yours |
| Trying the app | The story, its criteria, and what earlier trials have shown, with why the agent or you rejected some of it. The app runs beside this agent with your `copy_files`, so the agent can read them and all that the app shows |

### Secrets that cruisectl hides

In the story and in the texts above, cruisectl hides the logins that it has itself, and puts `(hidden)` in the place of tokens, keys and logins in forms that it knows. What you write yourself is treated like this:

- **What you write to an agent in a form** goes out as it is, without the logins that cruisectl has itself. cruisectl asks you first if a secret seems to be in there.
- **In your notes on lines, your reasons and the checks that you write,** it hides the secret. It asks you before it sends such a note, but not for a reason or a check.

A password in an ordinary sentence isn't found. Nothing is hidden in the files of the repo, in changes of them, in the names of its tests and in the pictures of an app.

### The services of agents

- Claude Code: `api.anthropic.com` and `platform.claude.com`
- OpenCode: one of `api.anthropic.com`, `api.openai.com`, `opencode.ai` and `openrouter.ai`, depending on the model you choose
- OpenCode with a model of Ollama: only this model, on your computer
- Codex: `api.openai.com`
- Antigravity CLI: `generativelanguage.googleapis.com`
- GitHub Copilot CLI: `api.github.com`, `api.githubcopilot.com`, `api.individual.githubcopilot.com`, `api.business.githubcopilot.com` and `api.enterprise.githubcopilot.com`

## What is sent to whom

| To | What | When |
|---|---|---|
| Your Jira site at `atlassian.net`, or `api.atlassian.com` | Your email and token, what cruisectl asks for, and your changes | While the engine runs, and when you run `cruisectl setup` or `cruisectl login` |
| `api.github.com`, or the API of your company's `ghe.com` address | The token of `gh` or your own, what cruisectl asks for, and your changes | The same, if a repo is on GitHub or your issues are there |
| The file server to which GitHub sends cruisectl for the log of a run | The request for the log, without a login | When a log is read |
| The remote of your repo | What Git needs to [fetch or push](#when-cruisectl-uses-git), with the login that your Git has | When an agent or an AI needs the repo |
| The service of an agent | Whatever the agent reads, and your notes on lines that you give it. With a [model on your computer](#only-models-on-your-computer), this stays there | While it works |
| The service of another AI, through its own program | [What each command needs](#what-an-ai-gets). With a [model on your computer](#only-models-on-your-computer), this stays there | When you use the command. For rules also by itself, if you have set [`rules_after`](pull-requests-with-ai.md#look-for-rules-by-itself) |
| `models.dev` or `models.opencode.ai` | OpenCode's own request for a list of AI models, without any of your texts | When OpenCode answers one of [these commands](#what-an-ai-gets), unless it uses a model of Ollama on your computer |
| `platform.claude.com` and `api.anthropic.com` | The agents' login for Claude Code, which [Claude Code itself](#how-the-login-for-claude-code-is-renewed) renews there | When this login ends within a few minutes and an agent starts or works |
| `github.com`, through your browser | [A report about a problem](problems.md#report-a-problem) | When you choose in `cruisectl bug-report` to open the form for a new issue. GitHub gets the report with the address, even if you don't submit the form. It only becomes public when you submit it |
| Your desktop, on the same computer | A notification such as "PAY-1: claude asks you", or with the name of the repo if there is no story, such as "pay#88". It has no names of people and no text of a story. Your desktop can show it on the lock screen or keep it | When an agent or a colleague needs you or a pipeline fails, unless you turn that off |

cruisectl adds a hidden mark with a random number to the stories, comments and logged time that it creates in Jira, and to comments that it edits. With it, cruisectl can find them again if the answer of Jira gets lost. On GitHub there is no mark: cruisectl looks for a new comment or issue of yours with the same text instead.

### How the login for Claude Code is renewed

The login of the agents for Claude Code ends after some hours. Shortly before that, cruisectl starts `claude auth status` in the folder with this login. Claude Code then renews the login at Anthropic and saves it. cruisectl itself sends the login nowhere.

This runs outside of the sandbox, like a Claude Code that you start yourself, but no agent can write to this folder. Agents that are working get the new login, because Anthropic doesn't accept the old one any more. Without a connection, cruisectl tries it again later. If Anthropic doesn't renew the login any more, cruisectl asks you to log in again.

### When cruisectl uses Git

- When it needs a repo for the first time, it makes a copy.
- It fetches when you start an agent for a story that has no work folder yet, and each time it prepares the question of an AI that looks for rules for the repo.
- For an agent that works by itself, it pushes the branch, and fetches again while the work goes on.
- Once after each start of the engine, it asks which branch is the main one, as soon as it needs the repo for an agent.
- While there is a [finished work folder](work-folders.md#finished-work-folders), it fetches after each start of the engine and once a day.

### What `:report` and `:demo` read

`:report` asks Jira and GitHub what you did on some days when you open it or press `R`. While it is open, it asks again by itself if somebody else logs in, or if the connection to the engine broke before the answer came.

- **Jira** gets the ID of your account and the dates. cruisectl looks through the stories of your board's projects that changed since then, with their history, comments and logged time, also those of other people, and shows only what is yours.
- **On GitHub** it does the same with the pull requests, commits and deployments of the repos in your settings.

`:demo` asks at the same moments:

- **From Jira** it reads the stories of the sprint with their descriptions, and after the end of the sprint also when their status changed. For days instead of a sprint, it reads the descriptions of finished stories on your board.
- **From GitHub** it reads which pull requests anybody merged in that time in the repos in your settings.
- Which stories agents worked on comes from your computer.

Reports and slides aren't stored and go to nobody, unless you copy them, save them in a file or let [an AI](#what-an-ai-gets) write their text. For a PowerPoint file, Pandoc gets the text and pictures of the slides on your computer, but none of your logins.

## What an AI gets

Besides agents, these commands use an AI. It runs in Claude Code, GitHub Copilot CLI or OpenCode, and in Codex only if you name it.

| Command | What it is for | What the AI gets |
|---|---|---|
| `:ai` with a note | Writes a story | The note and your template |
| `:ai` | Suggests stories | Titles of the stories on your board, the text of the epic you are in, the texts of two stories, and suggestions that you didn't want |
| `:improve` | Rewrites a story | Your note, your template, and the title and description of the story |
| `:ready` | Checks whether a story can start | The story with its comments, the names of its attachments, and the titles of its subtasks and linked stories |
| `:hints` | Looks at a pull request before your review | Its title, its text, its changed lines with those around them, the names of its files, and the title, description and criteria of its story |
| `:split` | Says how a big pull request could become several | The same, and how many lines the repo allows |
| `:answers` | Prepares answers to the comments in your pull request | Its title, text and comments, the lines that they are about with those around them, and the names of their files |
| `:rules` | Suggests rules for a repo | Up to 200 of the [review comments](#review-comments) that cruisectl keeps, but not who wrote them, with the names of their files and the numbers of their pull requests. The texts of `CLAUDE.md`, `GEMINI.md` and `AGENTS.md` in this repo, and suggestions that you didn't want |
| `:report text` | Turns your report into sentences | [The entries of the open page](#a-report-as-text) |
| `:demo text` | Writes your slides | The goal of the sprint, and [the stories that have a slide](#slides-for-a-demo) |

### How these programs run

They don't run in the sandbox, so cruisectl can't limit what else they contact. They start in an empty folder, and all but Codex start without tools. They use the login that you already have for them. Copilot gets a folder of its own to log in, but it can also use the login of `gh`.

**Codex** always keeps a few tools. None of them can change a file, run a program or reach the internet, and cruisectl hides your files from them. A text in a story or a pull request could still trick Codex into looking at files of the system, such as those in `/usr`. If your company or a newer Codex has switched on a tool that cruisectl switches off, nothing is sent. Codex also reads the instructions in your `~/.codex/AGENTS.md` and sends them to its service.

### What cruisectl asks you first

Before an AI gets something for the first time, cruisectl asks you and names the service. It remembers your yes for each command separately. **For pull requests and rules, a yes counts for all repos that let this program see their code.** cruisectl asks again each time:

- if Ollama doesn't say where a model runs
- before it uses another program than the first one in your settings, because that one doesn't work

### Secrets in texts for an AI

cruisectl looks for tokens, keys and logins in forms that it knows. A password in an ordinary sentence isn't found.

- **`:ready` and `:ai` without a note:** it puts `(hidden)` in their place. For `:ready`, it also hides the logins that it has itself.
- **`:improve` and `:ai` with a note:** it asks you and says where the secret seems to be, because the story would lack what is hidden. If you say yes, the text goes out as it is.
- **Pull requests, comments and rules:** it hides them, and leaves out files that look like a key or a login.
- **`:report text` and `:demo text`:** it hides them.

### Which AI may see a pull request

This is for `:hints`, `:split`, `:answers` and `:rules`. Only a program that `agents` allows in every folder of the repo may do it. It also has to be allowed for the projects of these stories:

- all that the pull request names
- all that the texts name which the AI gets with it: the story of the pull request, the comments and the lines of code. In code, a number such as `#7` counts only with the name of its repo

An issue in a repo that your settings don't know counts only if it is the story of the pull request, since the AI gets no text of the others. Until cruisectl has read your board for the first time, it can't tell which one that is, so all of them count.

**For `:rules`,** the program has to be allowed for all projects in `jira_projects` of the repo's folders, and for those of the stories that the comments, their pull requests or the rules of the repo name. A story that such a pull request names counts also if your settings don't know its repo. A comment is left out if cruisectl doesn't know what its pull request names.

### Names and comments of colleagues

- In the comments, and in the title and the text of the pull request beside them, cruisectl replaces your login and those of colleagues who have commented, after an `@`. Other names stay.
- For rules, only your own comments count, those of people who may change the repo, and those of cruisectl's own reviewer, of Copilot and of the AIs that you name in `ai_reviewers`. The names of the others in the texts of the comments stay.
- GitHub tells cruisectl who may change the repo, usually once you have said yes. It is asked before that if the allowed programs depend on which comments count. With `rules_after`, cruisectl also asks it without you, but only once you have said yes to an AI for rules, and at most once in 24 hours for each repo.

### What stays of the answers

What an AI says about a pull request stays on this computer until the pull request is closed or gone, or somebody else logs in. With it stay the lines of code that its hints are about and those beside them, unless one of these looks like it has a secret. cruisectl keeps only the last 100 of each kind.

### A report as text

With `:report text`, an AI turns the open page of the report into sentences. It gets the keys and titles of the stories, and for each entry what was done and the title of the commit or pull request. This also names repos, commit IDs, statuses, environments and which agent did it. After `:report client`, it only gets what a client sees.

It never gets hours, how long agents ran, dates, links, code, descriptions or comments. The text stays in the open window. It isn't stored and goes to nobody, unless you copy it or save it in a file.

### Slides for a demo

With `:demo text`, an AI writes the texts of your slides. It gets the goal of the sprint, and the title, the description and the criteria of each story that has a slide, as Jira or GitHub has them now. If you keep the text of a slide, its story isn't sent.

It never gets comments, attached files, pull requests or code, and cruisectl doesn't say who built something. In the description, cruisectl replaces the names of people who are mentioned after an `@`. Other names stay. The texts stay in the open window, unless you copy the slides or save them in a file.

## Only models on your computer

[Ollama](https://ollama.com) is a program that runs models on your computer. cruisectl uses it through OpenCode, so you need both. Let one of its models be the only entry in `programs`, and in `agents` of every repo that has any:

```toml
[ai]
programs = ["opencode: ollama/<model>"] # for all commands that use an AI

[[repos]]
path = "~/work/web"
jira_projects = ["PAY"] # the Jira projects of this repo
agents = ["opencode: ollama/<model>"] # who may see the code
```

Name the Jira projects of each repo, since its `agents` then count for their stories too. A model whose tag is `cloud` or ends in `-cloud` runs on the internet. Don't name one, since it lifts these limits.

What cruisectl can't prevent:

- It has to rely on what Ollama says about where a model runs. To turn off the models on the internet in Ollama itself, set `OLLAMA_NO_CLOUD=1` for it and start it again, as [its documentation](https://docs.ollama.com/faq) says. Without this setting, Ollama also connects to ollama.com by itself, for example for a list of models.
- The servers under `package_servers` can still receive data from an agent, so leave that empty.
- cruisectl still talks to Jira and GitHub, and the pull requests go to GitHub. If you ask Copilot there to review one, GitHub's AI service gets that code, whatever you set here.

`cruisectl models` only prints how to choose a model. It looks at nothing on your computer and asks nobody. If you download a model with `ollama pull`, Ollama gets it from its own servers, and these then know which model you chose. [Choose a model for your computer](agent-programs.md#choose-a-model-for-your-computer) says what to look for.

### What the form says before an agent starts

Before each start, cruisectl asks Ollama where the model runs, and refuses one that runs on the internet. For an agent that works by itself, it does so before each step. The form then says one of these:

- "As far as Ollama says, cruisectl sends your code to no AI service."
- The name of the service, such as: "Your code goes to OpenAI."

If the first sentence is missing, some of your code goes to a service, or Ollama hasn't confirmed where the model runs. If you change these settings, agents that are already running in a terminal go on with the AI they started with.

### How long that holds

If the form of an agent that works by itself said that your code goes to no AI service, that holds until the work on the story ends, also for the agent that reviews and if you change your settings. Copilot isn't asked for a review then, even with `copilot_review`. If your settings name a service for a later step, nothing is sent, and cruisectl asks you what to do.

It also holds for [the commands about pull requests, reports and slides](#the-same-for-the-other-commands), until the story goes from the list of the agents' work: when you take it off, or 30 days after it's done. For rules, it goes on for the comments and findings that cruisectl still has by then from pull requests of this story, until it deletes them.

An agent that you start in a terminal gives no such promise.

### The same for the other commands

cruisectl asks Ollama here too, before it asks you and again before each text. The question says where the model runs, or that nobody knows it. If your settings of OpenCode or `OLLAMA_BASE_URL` name an address for Ollama, the question before the first use shows it.

If a repo allows only models of Ollama in `agents`, these things go to no model elsewhere:

| Command | What stays here |
|---|---|
| `:ai`, `:improve`, `:ready` | The stories of its `jira_projects`, or its issues on GitHub |
| `:hints`, `:split`, `:answers`, `:rules` | The code and the comments of a pull request, if the limit is that of one of the repo's folders, or of the repo of a story that the pull request or the texts beside the code name |
| `:report text` | The whole page, if a repo or a story on it has the limit, or a story that one of its pull requests or titles names |
| `:demo text` | All stories, if one with a slide has the limit, or one that such a story or the goal of the sprint names |

For all but the first row, a story that you handed over with [the promise above](#how-long-that-holds) counts like one with the limit, whatever its repo. For rules, one such story in the repo is enough.

### Stories that have moved, and repos that your settings don't know

- **A story has moved to another project:** the settings of both projects count, and the promise holds under the old and the new key. cruisectl asks Jira or GitHub for the key. For a pull request or a report, it sends nothing if there is no answer.
- **cruisectl can't tell which story a pull request belongs to:** all that it names count. For rules, that is always so.
- **An issue on GitHub in a repo that your settings don't know:** the `agents` of all your repos count for it. A program has to be in each of these lists, and if one list has only models of Ollama, the issue goes to no model elsewhere. An issue there that is only mentioned doesn't count, except for rules.
- **`:report text`:** if a pull request names many issues of GitHub, the first 100 count. If cruisectl couldn't read which ones it names, the limits of all your repos count.

A repo also counts as unknown if it isn't under `[[repos]]` or has a new name on GitHub, and without `github` also if the folder is missing or its remote is a fork. So add each repo whose issues you see, and give it `github`. If a repo has several folders, give each of them `github`, since a missing one doesn't count without it. A repo without `agents` sets no limit.

## How to limit agents

In your [settings](settings.md#repos):

- **`agents`** names the programs that may see the code of a repo, and their model, such as `["claude: opus"]`. Only OpenCode needs a model there. Each repo has its own entry. In a repo without one, no agent gets the code. If you start one there, the form says what the agent would see and who gets that, and a yes adds the agent to `agents` until you delete it there.
- **`tools` and `package_servers`** are empty unless you fill them. Name only folders without secrets, and only servers you trust.
- **`copy_files`** names files that Git ignores and that the tests need, such as `.env.test`. It is empty unless you fill it. Agents can read what is in these files, so name none with a login that matters.
- **`programs = []`** under `[ai]` turns off all [commands that use an AI](#what-an-ai-gets). Agents still work.
- **`notifications = false`** at the top turns off notifications.

### Files that Git ignores

cruisectl copies the files in `copy_files` to these places:

- into the work folder, before an agent starts in a terminal or begins to build by itself
- to where the tests run for an agent that works by itself
- to where you run the tests of a repo from `:repos`
- to where an agent [tries the app](try-the-app.md), if your settings have a `start`. That agent can be of another service

cruisectl never commits or pushes them, but an agent in a terminal could commit one. Once it has ended, its entry in `:agents` warns you, so look there before you push. Both only work [as far as cruisectl can recognize the files](repos.md#prepare-a-repo).

### Titles of other stories

An agent and `:ready` get the titles of the subtasks and linked stories of a story, and those can belong to another project or repo. If its `agents` don't allow the program, cruisectl leaves the title out and tells the program so. For a project or repo that your settings don't know, it does the same as soon as one of your repos has `agents`.

`:ai` without a note leaves out such stories altogether, and says no for an epic of such a project. If a story has moved to another project, the `agents` of both projects count.

## What each login can do

[Setup](setup.md) names the scopes for tokens.

### Jira

A token without scopes can do everything that you can do in Jira. cruisectl reads your board and [what `:report` and `:demo` need](#what-report-and-demo-read). When you tell it to, it moves, ranks, creates and edits stories, writes comments, logs time and changes sprints. A story that you make of what an agent noticed is also linked to the stories that the agent worked on, and the form shows you its words first. If you undo the creation of a story, cruisectl deletes that story.

### GitHub

A classic token with `repo` can read and change all repos that you can, and so can most logins of `gh`. cruisectl uses it:

- to read pull requests, commits, runs, deployments and logs
- to look whether a repo of your settings suggests a setup when you start an agent
- to read the guides for agents and the rules of the main branch when you open `:repos` or the form before the start of an agent
- for what you do there, such as a review, a merge or a rerun

If your settings have [`[issues]`](setup.md#issues-on-github-instead-of-jira), cruisectl also reads the issues of the repos and the Project that you name there, with their comments, and which issues a pull request closes. It can't delete issues, and starts no agent for one. When you tell it to, it does this:

| You | cruisectl |
|---|---|
| Write or edit a comment | Writes it, and edits only yours |
| Create an issue | Reads the issue types of the repo, the labels that you name and who can be assigned. It puts the issue onto your Project if you use one, and asks first if the repo is public |
| Move an issue to another column | Changes the status of the issue or its field in your Project, or closes or reopens the issue. Before a move on a Project, it also asks which Projects the issue is in, up to 100, and what it has there in the field "Status" |
| Open the form that sends a pull request to the team | Asks the same, if your settings name a Project |
| Change the order or the sprint | Changes the place in the Project or the field for the sprint. Before that, it reads the order of the whole Project |
| Edit an issue | Changes only what you changed: the title, the text, the labels, the assignee, or the estimate in your Project. Around that, it reads the issue with the last versions of its text and who wrote them, and who can be assigned |

### Git and agents

- **Git:** fetching and pushing use the login that your Git already has. cruisectl doesn't store it.
- **Agents** have a login of their own, which you make when you start the first one. Claude Code uses your account, OpenCode, Codex and Antigravity CLI an API key, and GitHub Copilot CLI a token of GitHub. Work done with it counts towards your usage there. A model on your computer needs no login.
- **The token for Copilot** should only have the permission "Copilot Requests". All of GitHub's API is open to Copilot, and an agent could read this token. cruisectl never gives an agent the login that it uses for GitHub itself.

## How to delete everything

1. Save the work of agents that you want to keep. Commits that you haven't pushed may exist only in the data folder.
2. Run `cruisectl logout jira` and `cruisectl logout github`. This removes the tokens of cruisectl from the keyring. Deleting the folders alone doesn't.
3. Run `cruisectl stop`. It also ends agents and shells that are still running, and asks you before that.
4. Delete the settings, the data folder and the folder of the socket. If you use several profiles, do all of this for each one, with `--profile <name>` behind the commands. For the demo, stop it with `cruisectl stop --demo` and delete its folders.
5. Delete the tokens and API keys where you made them. `logout` only removes them from this computer.

Three things stay:

- the login of `gh`, and a login that Copilot has put into your keyring. cruisectl doesn't touch either
- what you sent to Jira, GitHub and the services of AIs
- what OpenCode 2 keeps of the [commands that use an AI](#what-an-ai-gets), such as stories, code and comments, in its own folder, usually `~/.local/share/opencode`

### What a logout deletes

Each of the two deletes what an AI said about pull requests, such as answers to comments that you haven't sent. Besides that:

- `cruisectl logout jira` deletes the Jira token, the saved board and the older copies of the database.
- `cruisectl logout github` deletes the GitHub token, the saved pull requests, runs, issues and [review comments](#review-comments), the rules that an AI suggested from them, what the tests from `:repos` have printed, also in older copies of the database, and the read-only copies of files for your editor.

Everything else stays, such as a newer database that you put aside, drafts, your notes, the log of your changes, and the folders, logins and conversations of agents.

## Known limits

- What an agent reads can go to the service of its AI, unless its model runs on your computer. The rules of that service apply.
- Every server that an agent can reach can receive data. Somebody who tricks an agent, for example with a text in a story, could make it send your code or its own login to their own account at that service. cruisectl limits the servers, but can't see what is sent to them.
- If a repo has a `.claude/settings.json`, it can allow Claude Code to do things without asking.
- Your company can set rules for Claude Code in its account. cruisectl can't check them before the start. The sandbox still holds.
- The [commands that use an AI](#what-an-ai-gets) have no sandbox. Hooks that your company sets for these programs can still run and see the texts, and the code of a pull request. What your company sets for Codex in its account can count too, and cruisectl only knows of it what Codex says about its tools.
- cruisectl looks for the logins of the agents before it pushes, but it only finds one that is written out as it is. An agent could have changed its form.

If you find a mistake here or a way around these limits, please [report it](../SECURITY.md).
