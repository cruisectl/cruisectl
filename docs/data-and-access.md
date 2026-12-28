# Data and access

What cruisectl stores, what coding agents can reach, and what is sent to whom. cruisectl runs on your computer. It has no server of its own and sends no usage data.

**A part of it, the engine, goes on in the background after you close cruisectl.** It keeps asking Jira and GitHub until you run `cruisectl stop`.

Agents that work by themselves aren't available yet. This page is about what works today:

- **Agents** that you start in a terminal. They work on your code.
- **Programs that write and check issues or look at pull requests.** `:ai` writes issues or suggests new ones, `:improve` rewrites one, `:ready` checks whether one is ready to start, and `:hints` looks at a pull request before your review. They use Claude Code, GitHub Copilot CLI or OpenCode, and Codex only if you name it.

An AI that prepares answers to the comments in your own pull requests is almost ready, and so is one that suggests rules for a repo from its review comments: the engine can already ask one, but no key or command starts it. What they get is on this page too.

## What is stored, and where

| What | Where |
|---|---|
| Your settings, with your Jira site and email, or the repos and the Project whose issues you see, but without tokens | `~/.config/cruisectl/<profile>.toml` |
| Your Jira token, and your GitHub token if you gave cruisectl one | The keyring of your system |
| Reports that you save | Where you say, as a normal file that only you can read. No logout deletes it |
| Everything else | `~/.local/share/cruisectl/<profile>/` |
| The socket of the engine | `$XDG_RUNTIME_DIR/cruisectl/<profile>/` |

`<profile>` is `default`, unless you chose another one with `--profile`. The demo uses `demo`.

The data folder is open only to your user, but nothing in it is encrypted. It contains:

- `cruisectl.db`: the saved board, pull requests and pipeline runs, your review notes, how far you have looked at pull requests, whether notifications are muted, what an AI said about your issues and pull requests, and a log of every change you made. It also keeps the review comments about code that it read in a pull request for you, for an agent or for prepared answers, and who wrote or changed them. With a comment of a bot, it keeps the names of the pull request's author and of everybody who wrote there before, since a bot can repeat their words. Of each pull request that it read for this, also of one without such comments, it keeps which issues the pull request has named. When cruisectl forgets an agent's work, it also keeps what its own reviewer found in the code. If it said for that issue that your code goes to no AI service, it notes this for the pull request of the work, also for one that it never read, and for each one that has named the issue. An AI can suggest rules for a repo from all of this. cruisectl keeps its last suggestions for each repo and those that you didn't want, until you run `cruisectl logout github` or somebody else logs in. It deletes these comments and findings after about a year. What it keeps of a pull request goes once it has no comment or finding of it any more and hasn't read it for about a year. `cruisectl logout github` deletes all of this at once. Until that logout, an older copy of the database can still have them. The findings also stay with an agent's work as long as it is on your list, even after the logout, and in older copies until `cruisectl logout jira` deletes these. Once agents can work by themselves, it also keeps what their last run of the tests and the setup has printed, and how their work on each issue went: the key of the issue and your Jira site, the repo, the agent and its model, times, prices and why it stopped. The record also has what they noticed outside of their issues. This record stays, also after a logout, but you can delete what they noticed with `x` in `:noticed`. An upgrade can leave an older copy beside it. If you [go back to an older version](reference.md#updates), the newer database stays as `cruisectl.db.newer`. No logout deletes this newer database, so delete it yourself.
- `logs`: the last seven log files. They can contain names, paths and error messages, but cruisectl removes the tokens it knows.
- `drafts`, `comments`, `edits`, `editing` and `editing-comments`: texts that aren't sent yet.
- `git`, `work`, `agents` and `trash`: copies of your repos, and the folders in which agents work. Removed work folders stay in the trash for at least two weeks. After that, cruisectl deletes them when the engine starts, unless something in them has changed or their repo isn't in your settings any more.
- `agent-homes`: the logins of agents and their conversations. **These logins are plain files, not entries in the keyring.** Beside each conversation, a file named `had-logins` has checksums of the logins it had, so that cruisectl can recognize them. The conversations can contain your code and the output of commands. cruisectl keeps them so that you can go on with an ended agent of Claude Code, and doesn't delete them.
- `read-only`: copies of files of pull requests that you opened in your editor. While the engine runs, it deletes them after about a day. All of them go when you run `cruisectl logout github`.
- `agent-temp` and `ai`: temporary files. If you use Copilot to write issues, its login can be in `ai/copilot`, or in your keyring.
- `last-crash.json`: when and where in its code the window of cruisectl crashed the last time, and its version. It has no text from Jira, GitHub or an agent, and is only for [`cruisectl bug-report`](reference.md#report-a-problem).
- `panes.json`: which panes you have open.
- `ai-consents.json`: which AI may get your texts.
- `ai-rejected.json`: titles that an AI suggested and you didn't want.
- `jira-not-now`: that you don't want to be asked about Jira at the start.
- `engine.lock` and `run`: what the engine needs to run.

## What agents can read, change and reach

An agent in a terminal runs in a sandbox, which needs Linux and bubblewrap. Without a working sandbox, no agent starts.

| | |
|---|---|
| **Reads** | The issue with the titles of its subtasks and linked issues and the names of its attachments, but not the text of its comments. Your name and email address for Git. All files in its work folder, also those that Git ignores. The whole history of the repo with all branches. The programs of your system, some files in `/etc`, and the folders you name under `tools` |
| **Changes** | Its work folder, a Git folder of its own and its temporary files |
| **Reaches** | The service of its AI, or one model of Ollama on your computer, and the servers you name under `package_servers` |
| **Doesn't see** | The rest of your home folder, your SSH keys, your keyring, your Jira and GitHub tokens, the other programs that are running and your local network |

An agent can read its own login, because it needs it to work. cruisectl keeps its file tools away from it, but a command that the agent runs can still read it.

Agents ask before they change files or run commands, with [some exceptions](guide.md#an-agent-for-a-story). Don't rely on these questions to protect your data: they help you to follow along. What limits an agent is the sandbox.

cruisectl doesn't push the commits of these agents, and the agents don't get your logins for Git. You push them yourself.

The programs that write and check issues don't run in the sandbox, so cruisectl can't limit what else they contact. They start in an empty folder and don't get your code. All but Codex start without tools. The same programs look at pull requests, prepare answers to comments and suggest rules for a repo. Only for the first two do they get code from its files. For a look with `:hints`, it's the changed lines with those around them, and the names of the files. For answers, it's the lines that the comments are about, with those around them, and the names of their files.

- **Their login** is the one that you already have for them. Copilot gets a folder of its own to log in, but it can also use the login of `gh`.
- **Codex** always keeps a few tools. None of them can change a file, run a program or reach the internet, and cruisectl hides your files from them. A text in an issue or a pull request could still trick Codex into looking at files of the system, such as those in `/usr`. If your company or a newer Codex has switched on a tool that cruisectl switches off, nothing is sent. Codex also reads the instructions in your `~/.codex/AGENTS.md` and sends them to its service.

A shell that you open with `:shell` is your normal shell. It can do what you can do.

## What is sent to whom

| To | What | When |
|---|---|---|
| Your Jira site at `atlassian.net`, or `api.atlassian.com` | Your email and token, what cruisectl asks for, and your changes | While the engine runs, and when you run `cruisectl setup` or `cruisectl login` |
| `api.github.com`, or the API of your company's `ghe.com` address | The token of `gh` or your own, what cruisectl asks for, and your changes | The same, if a repo is on GitHub or your issues are there |
| The file server to which GitHub sends cruisectl for the log of a run | The request for the log, without a login | When a log is read |
| The remote of your repo | What Git needs to fetch, or to ask which branch is the main one, with the login that your Git has | It fetches when you start an agent for an issue that has no work folder yet, and each time an AI looks for rules for the repo. If cruisectl has no copy of the repo yet, it makes one first. It asks once after each start of the engine, as soon as it needs the repo for an agent |
| The service of the AI, through its own program | For `:ai` with a note, the note and your template. For `:ai` without one, titles of the issues on your board, the text of the epic you are in, if there is one, the texts of two issues, and suggestions that you didn't want. For `:improve`, your note, your template, and the title and description of the issue. For `:ready`, the issue with its comments, the names of its attachments, and the titles of its subtasks and linked issues. For a look at a pull request with `:hints`, its title, its text, its changed lines with those around them, the names of its files, and the title, description and criteria of its issue. For answers to comments, the title and text of your pull request, its comments, the lines that they are about with those around them, and the names of their files. For rules for a repo, up to 200 of the review comments that cruisectl keeps, with the names of the files that they are about and the numbers of their pull requests, the texts of `CLAUDE.md`, `GEMINI.md` and `AGENTS.md` in this repo, and suggestions that you didn't want, but not who wrote a comment. For an agent, whatever it reads, and your notes on lines that you give it. With a [model on your computer](#only-models-on-your-computer), this stays there | When you use them |
| `models.dev` or `models.opencode.ai` | OpenCode's own request for a list of AI models, without any of your texts | When OpenCode answers `:ai`, `:improve`, `:ready` or `:hints` or prepares answers to comments or suggests rules for a repo, unless it uses a model of Ollama on your computer |
| `api.anthropic.com` | The access token of the agents' login for Claude Code | When this login has changed while an agent ran |
| `github.com`, through your browser | A report about a problem | When you choose in `cruisectl bug-report` to open the form for a new issue |
| Your desktop, on the same computer | A notification such as "PAY-1: claude asks you" or "PAY-1: a colleague commented", or with the name of the repo if there is no issue, such as "pay#88". Without names of people or any text of an issue. Your desktop can show it on the lock screen or keep it | When an agent or a colleague needs you or a pipeline fails, unless you turn that off |

The request to `api.anthropic.com` is a check by cruisectl itself. Claude Code can renew its login while it works. Before cruisectl keeps the new one, it asks Anthropic which account it belongs to, so that an agent can't swap your login for another one. The address it asks, `/api/oauth/profile`, isn't in Anthropic's public documentation.

These are the services that agents reach:

- Claude Code: `api.anthropic.com` and `platform.claude.com`
- OpenCode: one of `api.anthropic.com`, `api.openai.com`, `opencode.ai` and `openrouter.ai`, depending on the model you choose
- OpenCode with a model of Ollama: only this model, on your computer
- Codex: `api.openai.com`
- Gemini CLI: `generativelanguage.googleapis.com`

`:report` asks Jira and GitHub what you did on some days when you open it or press `R`. While it is open, it asks again by itself if somebody else logs in, or if the connection to the engine broke before the answer came. For that, Jira gets the ID of your account and the dates. cruisectl looks through the stories of your board's projects that changed since then, with their history, comments and logged time, also those of other people, and shows only what is yours. On GitHub it does the same with the pull requests, commits and deployments of the repos in your settings. The report isn't stored and goes to nobody, unless you copy it or save it in a file.

`:demo` asks at the same moments. From Jira it reads the stories of the sprint with their descriptions, and after the end of the sprint also when their status changed. For days instead of a sprint, it reads the descriptions of finished stories on your board. From GitHub it reads which pull requests anybody merged in that time in the repos in your settings. Which stories agents worked on comes from your computer. The slides aren't stored and go to nobody either, unless you copy them or save them in a file. For a PowerPoint file, Pandoc gets their text and pictures on your computer, but none of your logins.

cruisectl adds a hidden mark with a random number to the issues, comments and logged time that it creates in Jira, and to comments that it edits. With it, cruisectl can find them again if the answer of Jira gets lost. Comments on issues on GitHub get no mark. If GitHub's answer gets lost, cruisectl looks for a new comment of yours with the same text.

`cruisectl bug-report` shows you a [report about a problem](reference.md#report-a-problem) and sends nothing by itself. If you open the form with it, GitHub gets the report as part of the address, even if you don't submit the form. It only becomes public when you submit it.

## What each login can do

- **Jira:** a token without scopes can do everything that you can do in Jira. cruisectl reads your board, for `:report` the history and the logged time of issues in its projects, and for `:demo` the stories of a sprint with changes of their status. It moves, ranks, creates and edits issues, writes comments, logs time and changes sprints when you tell it to. If you undo the creation of an issue, it deletes that issue.
- **GitHub:** a classic token with `repo` can read and change all repos that you can, and so can most logins of `gh`. cruisectl uses it to read pull requests, commits, runs, deployments and logs, and for what you do there, such as a review, a merge or a rerun. If your settings have [`[issues]`](setup.md#issues-on-github-instead-of-jira), cruisectl also reads the issues of the repos and the Project that you name there, with their comments, and which issues a pull request closes. It writes comments on issues and edits yours when you tell it to. When you move an issue to another column, it changes the status of the issue or its field in your Project, or closes or reopens the issue. Before a move on a Project, it also asks which Projects the issue is in, up to 100, and what it has there in the field "Status". It can't edit or create issues yet, and starts no agent for one.
- **Git:** fetching uses the login that your Git already has. cruisectl doesn't store it.
- **Agents:** they have a login of their own, which you make when you start the first one. Claude Code uses your account, OpenCode, Codex and Gemini CLI an API key. Work done with it counts towards your usage there. A model on your computer needs no login.

[Setup](setup.md) names the scopes for tokens.

## How to limit agents

In your [settings](reference.md#what-agents-and-tests-can-reach):

- `agents` names the programs that may see the code of a repo, and their model, such as `["claude: opus"]`. Claude Code, Codex and Gemini CLI also work without a model there, OpenCode doesn't. Each repo has its own entry. A repo without one gets no agent.
- `tools` and `package_servers` are empty unless you fill them. Name only folders without secrets, and only servers you trust.
- `copy_files` names files that Git ignores and that the tests of a repo need, such as `.env.test`. cruisectl copies these files into the work folder before an agent starts in a terminal, and once agents can work by themselves, also into the work folder of the one that builds, and to where its tests run. It is empty unless you fill it. Agents can read what is in these files, so name none with a login that matters. cruisectl never commits or pushes them, but an agent in a terminal could commit one. Once it has ended, its entry in `:agents` warns you, so look there before you push. Both only work [as far as cruisectl can recognize the files](reference.md#prepare-a-repo).
- `programs = []` under `[ai]` turns off the programs that write and check issues, look at pull requests, prepare answers to comments and suggest rules for a repo.
- `notifications = false` at the top turns off notifications.

Before an AI program gets texts from your Jira account, or issues from GitHub, for `:ai`, `:improve` or `:ready`, cruisectl asks you and names the service. It remembers your yes, separately for writing, improving and checking. If Ollama doesn't say where a model runs, cruisectl asks each time. If the first program in your settings doesn't work, it asks again each time before it uses another one.

cruisectl also looks in these texts for tokens, keys and logins in forms that it knows. In what `:ready` sends, and `:ai` without a note, it puts `(hidden)` in their place. Before `:improve`, and before `:ai` with a note, it asks you instead and says where the secret seems to be, because the issue would lack what is hidden. If you say yes, the text goes out as it is. A password in an ordinary sentence isn't found.

Before an AI program looks at a pull request, prepares answers to its comments, or suggests rules for a repo, cruisectl asks you as well, separately for each of the three:

- Only a program that `agents` allows in every folder of the repo may do it. It also has to be allowed for the projects of all issues that the pull request names. An issue in a repo that your settings don't know counts only if it is the issue of the pull request, since the AI gets no text of the others. Until cruisectl has read your board for the first time, it can't tell which one that is, so all of them count. For rules, it has to be allowed for all projects in `jira_projects` of the repo's folders, and for those of the issues that the pull requests of the comments name. Here an issue counts also if your settings don't know its repo, since cruisectl can't tell any more which issue such a pull request was about. A comment doesn't count if cruisectl doesn't know what its pull request names.
- Your yes counts for all repos that let this program see their code. As for issues, cruisectl asks each time if Ollama doesn't say where a model runs, and before it uses another program than your first one.
- cruisectl leaves out files that look like a key or a login and hides what looks like a token, but it doesn't recognize every password.
- In these comments, and in the title and the text of the pull request beside them, cruisectl replaces your login and those of colleagues who have commented, after an `@`. Other names stay.
- For rules, only your own comments count, those of people who may change the repo, and those of cruisectl's own reviewer, of Copilot and of the AIs that you name in `ai_reviewers`. GitHub tells cruisectl who may change the repo, usually once you have said yes. It is asked before that if the allowed programs depend on which comments count. The names of the others in the texts of the comments stay.
- What it says about a pull request stays on this computer, with the lines of code that its hints are about and those beside them, unless one of these looks like it has a secret, until the pull request is closed or gone, or somebody else logs in. cruisectl keeps only the last 100 of each kind.

### Only models on your computer

[Ollama](https://ollama.com) is a program that runs models on your computer. cruisectl uses it through OpenCode, so you need both. Let one of its models be the only entry in `programs`, and in `agents` of every repo that has any:

```toml
[ai]
programs = ["opencode: ollama/qwen3:8b"] # for :ai, :improve, :ready and pull requests

[[repos]]
path = "~/work/web"
jira_projects = ["PAY"] # the Jira projects of this repo
agents = ["opencode: ollama/qwen3:8b"] # who may see the code
```

- **Agents:** before each start, cruisectl asks Ollama where the model runs, and refuses one that runs on the internet. Before the start, the form says: "As far as Ollama says, cruisectl sends your code to no AI service." If this sentence is missing, Ollama hasn't confirmed it, or the agent uses a service. The servers under `package_servers` can still receive data, so leave that empty. If you change these settings, agents that are already running go on with the AI they started with.
- **`:ai`, `:improve` and `:ready`:** cruisectl asks Ollama here too, before it asks you and again before each text. The question says where the model runs, or that nobody knows it. If a repo allows only models of Ollama in `agents` and names its Jira projects in `jira_projects`, as above, cruisectl sends the issues of these projects only to a model on this computer. A model with a name like `gpt-oss:120b-cloud` in `agents` lifts this limit. cruisectl has to rely on what Ollama says. To turn off the models on the internet in Ollama itself, set `OLLAMA_NO_CLOUD=1` for it and start it again, as [its documentation](https://docs.ollama.com/faq) says. Without this setting, Ollama also connects to ollama.com by itself, for example for a list of models. With it, we saw no such connection when we tried it. If your settings of OpenCode or `OLLAMA_BASE_URL` name an address for Ollama, the question before the first use shows it.
- **Issues on GitHub:** they need no `jira_projects`. What `agents` says for a repo counts for its issues too. If your settings don't say which repo an issue belongs to, the `agents` of all your repos count for it: a program has to be in each of these lists, and if one list has only models of Ollama, the issue goes to no model elsewhere. That is so for a repo that isn't under `[[repos]]` and for one that has a new name on GitHub, and without `github` also if the folder is missing or its remote is a fork. So add each repo whose issues you see, and give it `github`. If a repo has several folders, give each of them `github`, since a missing one doesn't count without it. A repo without `agents` sets no limit.
- **Looks at pull requests, answers to comments and rules for a repo:** the same check, before the question and each time. With only models of Ollama in `agents` of one of the repo's folders, or of a repo of the issue's project, the code and the comments go to no model elsewhere. Once agents can work by themselves, the same is true for an issue that you handed over to one, if cruisectl said then that your code goes to no AI service. For rules, one such issue in the repo is enough. An agent that you start in a terminal gives no such promise. The promise ends when the issue goes from the list of the agents' work: when you take it off, or 30 days after it's done. For rules, it goes on for the comments and findings that cruisectl still has by then from pull requests of this issue, until it deletes them.

cruisectl still talks to Jira and GitHub. If you ask Copilot on GitHub to review a pull request, GitHub's AI service gets that code, whatever you set here.

[The reference](reference.md#agents-that-work-by-themselves) says what a model for agents has to be able to do.

## How to delete everything

1. Save the work of agents that you want to keep. Commits that you haven't pushed may exist only in the data folder.
2. Run `cruisectl logout jira` and `cruisectl logout github`. This removes the tokens of cruisectl from the keyring. Deleting the folders alone doesn't.
3. Run `cruisectl stop`. It also ends agents and shells that are still running, and asks you before that.
4. Delete the settings, the data folder and the folder of the socket. If you use several profiles, do all of this for each one, with `--profile <name>` behind the commands. For the demo, stop it with `cruisectl stop --demo` and delete its folders.
5. Delete the tokens and API keys where you made them. `logout` only removes them from this computer.

The login of `gh` stays, and so does a login that Copilot has put into your keyring. cruisectl doesn't touch either.

A logout alone deletes less. Each of the two also deletes what an AI said about pull requests, such as answers to comments that you haven't sent:

- `cruisectl logout jira` deletes the Jira token, the saved board and the older copies of the database.
- `cruisectl logout github` deletes the GitHub token, the saved pull requests, runs, issues, review comments and the rules that an AI suggested from them, also in older copies of the database, and the read-only copies of files for your editor.

Everything else stays, such as a newer database that you put aside, drafts, your notes, the log of your changes, and the folders, logins and conversations of agents.

What you sent to Jira, GitHub and the services of AIs stays there. OpenCode 2 also keeps the texts from `:ai`, `:improve` and `:ready`, and all that it got for looks at pull requests, for answers to comments and for rules, such as code, comments and the title and text of the pull request, in its own folder, usually `~/.local/share/opencode`. No logout deletes them.

## Known limits

- What an agent reads can go to the service of its AI, unless its model runs on your computer. cruisectl can't take it back, and the rules of that service apply.
- Every server that an agent can reach can receive data. Somebody who tricks an agent, for example with a text in an issue, could make it send your code or its own login to their own account at that service. cruisectl limits the servers, but can't see what is sent to them.
- If a repo has a `.claude/settings.json`, it can allow Claude Code to do things without asking.
- Your company can set rules for Claude Code in its account. cruisectl can't check them before the start. The sandbox still holds.
- `:ai`, `:improve`, `:ready`, looks at pull requests, answers to comments and rules for a repo have no sandbox. Hooks that your company sets for these programs can still run and see the texts, and the code of a pull request. What your company sets for Codex in its account can count too, and cruisectl only knows of it what Codex says about its tools.
- Everything on GitHub and most changes in Jira have only been tested against mock servers so far, and agents in a terminal haven't been tried with a real login yet. With a real Ollama, they have only been tried with small models and small changes.

If you find a mistake here or a way around these limits, please [report it](../SECURITY.md).
