# Data and access

What cruisectl stores, what coding agents can reach, and what is sent to whom. cruisectl runs on your computer. It has no server of its own and sends no usage data.

**A part of it, the engine, goes on in the background after you close cruisectl.** It keeps asking Jira and GitHub until you run `cruisectl stop`.

Agents that work by themselves aren't available yet. This page is about the agents that you start in a terminal, and about the AI programs that write and check issues. An AI that looks at a pull request before your review is almost ready: the engine can already ask one, but no key or command starts it. What it gets is on this page too.

## What is stored, and where

| What | Where |
|---|---|
| Your settings, with your Jira site and email but without tokens | `~/.config/cruisectl/<profile>.toml` |
| Your Jira token, and your GitHub token if you gave cruisectl one | The keyring of your system |
| Reports that you save | Where you say, as a normal file that only you can read. No logout deletes it |
| Everything else | `~/.local/share/cruisectl/<profile>/` |
| The socket of the engine | `$XDG_RUNTIME_DIR/cruisectl/<profile>/` |

`<profile>` is `default`, unless you chose another one with `--profile`. The demo uses `demo`.

The data folder is open only to your user, but nothing in it is encrypted. It contains:

- `cruisectl.db`: the saved board, pull requests and pipeline runs, your review notes, how far you have looked at pull requests, what an AI said about your issues and pull requests, what the last run of the tests and their setup has printed for a story that an agent works on by itself, and a log of every change you made. An upgrade can leave an older copy beside it. If you [go back to an older version](reference.md#updates), the newer database stays as `cruisectl.db.newer`. No logout deletes it, so delete it yourself.
- `logs`: the last seven log files. They can contain names, paths and error messages, but cruisectl removes the tokens it knows.
- `drafts`, `comments`, `edits`, `editing` and `editing-comments`: texts that aren't sent yet.
- `git`, `work`, `agents` and `trash`: copies of your repos, and the folders in which agents work. Removed work folders stay in the trash for at least two weeks.
- `agent-homes`: the logins of agents and their conversations. **These logins are plain files, not entries in the keyring.** The conversations can contain your code and the output of commands. cruisectl keeps them so that you can go on with an ended agent of Claude Code, and doesn't delete them.
- `read-only`: copies of files of pull requests that you opened in your editor. While the engine runs, it deletes them after about a day. All of them go when you run `cruisectl logout github`.
- `agent-temp` and `ai`: temporary files. If you use Copilot to write issues, its login can be in `ai/copilot`, or in your keyring.
- `last-crash.json`: when and where in its code the window of cruisectl crashed the last time, and its version. It has no text from Jira, GitHub or an agent, and is only for [`cruisectl bug-report`](reference.md#report-a-problem).
- `panes.json`, `ai-consents.json`, `ai-rejected.json`, `jira-not-now`, `engine.lock` and `run`: your panes, which AI may get your texts, titles from an AI that you didn't want, and small files that cruisectl needs to work.

## What agents can read, change and reach

An agent in a terminal runs in a sandbox, which needs Linux and bubblewrap. Without a working sandbox, no agent starts.

| | |
|---|---|
| **Reads** | The issue with the titles of its subtasks and linked issues and the names of its files, but not the text of its comments. Your name and email address for Git. All files in its work folder, also those that Git ignores. The whole history of the repo with all branches. The programs of your system, some files in `/etc`, and the folders you name under `tools` |
| **Changes** | Its work folder, a Git folder of its own and its temporary files |
| **Reaches** | The service of its AI, or one model of Ollama on your computer, and the servers you name under `package_servers` |
| **Doesn't see** | The rest of your home folder, your SSH keys, your keyring, your Jira and GitHub tokens, your other programs and your local network |

An agent can read its own login, because it needs it to work. cruisectl keeps its file tools away from it, but a command that the agent runs can still read it.

Agents ask before they change files or run commands, with [some exceptions](guide.md#an-agent-for-a-story). These questions help you to follow along. The limit is the sandbox.

cruisectl doesn't push the commits of these agents.

The programs that write and check issues (`:ai`, `:improve` and `:ready`) don't run in the sandbox. They are started in an empty folder, without tools apart from those of Codex below, and don't get your code. Only a look at a pull request sends them code: its changed lines with those around them, and the names of its files. Codex always keeps a few tools. None of them can change a file, run a program or reach the internet, and cruisectl hides your files from them. A story or a pull request can still get it to find out what is in the files of the system, such as those in `/usr`. If your company or a newer Codex has switched on a tool that cruisectl switches off, nothing is sent. They use the login that you already have for them. Codex also reads the instructions in your `~/.codex/AGENTS.md` and sends them to its service. Copilot gets a folder of its own to log in, but it can also use the login of `gh`. Without a sandbox, cruisectl can't limit what else they contact.

A shell that you open with `:shell` is your normal shell. It can do what you can do.

## What is sent to whom

| To | What | When |
|---|---|---|
| Your Jira site at `atlassian.net`, or `api.atlassian.com` | Your email and token, what cruisectl asks for, and your changes | While the engine runs, and when you run `cruisectl setup` or `cruisectl login` |
| `api.github.com`, or the API of your company's `ghe.com` address | The token of `gh` or your own, what cruisectl asks for, and your changes | The same, if a repo is on GitHub |
| The storage that GitHub names for a log | The request for the log, without a login | When a log is read |
| The remote of your repo | What Git needs to fetch, with the login that your Git has | When you start an agent, and when cruisectl looks after its folder |
| The service of the AI, through its own program | For `:ai`, your note, your template, and titles and texts of issues. For `:improve`, your note, your template, and the title and description of the issue. For `:ready`, the issue with its comments and the names of its files and linked issues. For a look at a pull request, its title, its text, its changed lines with those around them, the names of its files, and the title, description and criteria of its issue. For an agent, whatever it reads. With a [model on your computer](#only-models-on-your-computer), this stays there | When you use them |
| `api.anthropic.com` | The access token of the agents' login for Claude Code | When this login has changed while an agent ran |
| `github.com`, through your browser | A report about a problem | When you choose in `cruisectl bug-report` to open the form for a new issue |
| Your desktop, on the same computer | A notification such as "PAY-1: claude asks you" or "PAY-1: a colleague commented", or with the name of the repo if there is no story, such as "pay#88". Without names of people or any text of a story. Your desktop can show it on the lock screen or keep it | When an agent or a colleague needs you or a pipeline fails, unless you turn that off |

The request to `api.anthropic.com` is a check by cruisectl itself. Claude Code can renew its login while it works. Before cruisectl keeps the new one, it asks Anthropic which account it belongs to, so that an agent can't swap your login for another one. The address it asks, `/api/oauth/profile`, isn't in Anthropic's public documentation.

These are the services that agents reach:

- Claude Code: `api.anthropic.com` and `platform.claude.com`
- OpenCode: one of `api.anthropic.com`, `api.openai.com`, `opencode.ai` and `openrouter.ai`, depending on the model you choose
- OpenCode with a model of Ollama: only this model, on your computer
- Codex: `api.openai.com`

`:report` asks Jira and GitHub what you did on some days when you open it or press `R`. While it is open, it asks again by itself if somebody else logs in, or if the connection to the engine broke before the answer came. For that, Jira gets the ID of your account and the dates. cruisectl looks through the stories of your board's projects that changed since then, with their history, comments and logged time, also those of other people, and shows only what is yours. On GitHub it does the same with the pull requests, commits and deployments of the repos in your settings. The report isn't stored and goes to nobody, unless you copy it or save it in a file.

`:demo` asks at the same moments. From Jira it reads the stories of the sprint with their descriptions, and after the end of the sprint also when their status changed. For days instead of a sprint, it reads the descriptions of finished stories on your board. From GitHub it reads which pull requests anybody merged in that time in the repos in your settings. Which stories agents worked on comes from your computer. The slides aren't stored and go to nobody either, unless you copy them or save them in a file.

cruisectl adds a hidden mark with a random number to the issues, comments and logged time that it creates in Jira, and to comments that it edits. With it, cruisectl can find them again if the answer of Jira gets lost.

`cruisectl bug-report` shows you a [report about a problem](reference.md#report-a-problem) and sends nothing by itself. If you open the form with it, GitHub gets the report as part of the address, even if you don't submit the form. It only becomes public when you submit it.

## What each login can do

- **Jira:** a token without scopes can do everything that you can do in Jira. cruisectl reads your board, for `:report` the history and the logged time of issues in its projects, and for `:demo` the stories of a sprint with changes of their status. It moves, ranks, creates and edits issues, writes comments, logs time and changes sprints when you tell it to. If you undo the creation of an issue, it deletes that issue.
- **GitHub:** a classic token with `repo` can read and change all repos that you can, and so can most logins of `gh`. cruisectl uses it to read pull requests, commits, runs, deployments and logs, and for what you do there, such as a review, a merge or a rerun.
- **Git:** fetching uses the login that your Git already has. cruisectl doesn't store it.
- **Agents:** they have a login of their own, which you make when you start the first one. Claude Code uses your account, OpenCode and Codex an API key. Work done with it counts towards your usage there. A model on your computer needs no login.

[Setup](setup.md) names the scopes for tokens.

## How to limit agents

In your [settings](reference.md#what-agents-and-tests-can-reach):

- `agents` names the programs that may see the code of a repo, and their model, such as `["claude: opus"]`. Claude Code also works without a model there, OpenCode doesn't. Each repo has its own entry. A repo without one gets no agent.
- `tools` and `package_servers` are empty unless you fill them. Name only folders without secrets, and only servers you trust.
- `copy_files` is empty unless you fill it. Agents can read what is in these files, so name none with a login that matters. cruisectl never commits or pushes them, [as far as it can recognize them](reference.md#prepare-a-repo).
- `programs = []` under `[ai]` turns off the programs that write and check issues and look at pull requests.
- `notifications = false` at the top turns off notifications.

Before an AI program looks at a pull request, cruisectl asks you as well. Only a program that `agents` allows in every folder of the repo may do it, and it also has to be allowed for the projects of all issues that the pull request names. Your yes counts for all repos that let this program see their code. As for issues, cruisectl doesn't remember it if nobody knows where a model of Ollama runs, and asks each time before it uses another program than your first one. cruisectl leaves out files that look like a key or a login and hides what looks like a token, but it doesn't recognize every password. The answer stays on this computer until the pull request is closed or gone, or somebody else logs in. cruisectl keeps only the last 100.

Before an AI program gets texts from your Jira account for `:ai`, `:improve` or `:ready`, cruisectl asks you and names the service. It remembers your yes, separately for writing, improving and checking, but not if nobody knows where a model of Ollama runs. If the first program in your settings doesn't work, it asks again each time before it uses another one.

### Only models on your computer

[Ollama](https://ollama.com) is a program that runs models on your computer. cruisectl uses it through OpenCode, so you need both. Let one of its models be the only entry in `programs`, and in `agents` of every repo that has any:

```toml
[ai]
programs = ["opencode: ollama/qwen3:8b"] # for :ai, :improve, :ready and looks at pull requests

[[repos]]
path = "~/work/web"
agents = ["opencode: ollama/qwen3:8b"] # who may see the code
```

- **Agents:** before each start, cruisectl asks Ollama where the model runs, and refuses one that runs on the internet. Before the start, the form says: "As far as Ollama says, cruisectl sends your code to no AI service." If this sentence is missing, Ollama hasn't confirmed it, or the agent uses a service. The servers under `package_servers` can still receive data, so leave that empty. Agents that run already keep their AI until they end.
- **`:ai`, `:improve` and `:ready`:** cruisectl asks Ollama here too, before it asks you and again before each text. The question says where the model runs, or that nobody knows it. With only models of Ollama in `agents`, as above, the issues of that repo's project go to no model elsewhere. cruisectl has to rely on the answer. To turn off the models on the internet in Ollama itself, set `OLLAMA_NO_CLOUD=1` for it and start it again, as [its documentation](https://docs.ollama.com/faq) says. If your settings of OpenCode or `OLLAMA_BASE_URL` name an address for Ollama, the question before the first use shows it.
- **Looks at pull requests:** the same check, before the question and before each look. With only models of Ollama in `agents` of one of the repo's folders, or of a repo of the issue's project, the code goes to no model elsewhere. The same is true if cruisectl said that a story sends your code to no AI service when you handed it over to an agent. This promise ends when the story goes from the list of the agents' work: when you take it off, or 30 days after it's done.

cruisectl still talks to Jira and GitHub. If you ask Copilot on GitHub to review a pull request, it reads that too.

[The reference](reference.md#agents-that-work-by-themselves) says what a model for agents has to be able to do.

## How to delete everything

1. Save the work of agents that you want to keep. Commits that you haven't pushed may exist only in the data folder.
2. Run `cruisectl logout jira` and `cruisectl logout github`. This removes the tokens of cruisectl from the keyring. Deleting the folders alone doesn't.
3. Run `cruisectl stop`.
4. Delete the settings, the data folder and the folder of the socket. If you use several profiles, do all of this for each one, with `--profile <name>` behind the commands. For the demo, stop it with `cruisectl stop --demo` and delete its folders.
5. Delete the tokens and API keys where you made them. `logout` only removes them from this computer.

The login of `gh` stays, and so does a login that Copilot has put into your keyring. cruisectl doesn't touch either.

A logout alone deletes the token and the saved board, or the token, the saved pull requests and runs, and the read-only copies of files for your editor. Either one also deletes what an AI said about pull requests. Everything else stays, such as a newer database that you put aside, drafts, your notes, the log of your changes, and the folders, logins and conversations of agents.

What you sent to Jira, GitHub and the services of AIs stays there. OpenCode 2 also keeps the texts from `:ai`, `:improve` and `:ready`, and the code from looks at pull requests, in its own folder, usually `~/.local/share/opencode`. No logout deletes them.

## Known limits

- What an agent reads can go to the service of its AI, unless its model runs on your computer. cruisectl can't take it back, and the rules of that service apply.
- Every server that an agent can reach can receive data, also in somebody else's account there. This includes your code and the agent's own login. cruisectl limits the servers, but can't see what is sent to them.
- If a repo has a `.claude/settings.json`, it can allow Claude Code to do things without asking.
- Your company can set rules for Claude Code in its account. cruisectl can't check them before the start. The sandbox still holds.
- `:ai`, `:improve`, `:ready` and looks at pull requests have no sandbox. Hooks that your company sets for these programs can still run and see the texts, and the code of a pull request. What your company sets for Codex in its account can count too, and cruisectl only knows of it what Codex says about its tools.
- Everything on GitHub and most changes in Jira have only been tested against mock servers so far, and agents in a terminal haven't been tried with a real login yet. With a real Ollama, they have only been tried with small models and small changes.

If you find a mistake here or a way around these limits, please [report it](../SECURITY.md).
