# Data and access

What cruisectl stores, what coding agents can reach, and what is sent to whom. cruisectl runs on your computer. It has no server of its own and sends no usage data.

**A part of it, the engine, goes on in the background after you close cruisectl.** It keeps asking Jira and GitHub until you run `cruisectl stop`.

These parts of cruisectl use an AI:

- **Agents** work on your code, with you in a terminal or [by themselves](#agents-that-work-by-themselves). None of them starts before you say so.
- **Programs that write and check issues, look at pull requests, or write the text of a report or slides.** `:ai` writes issues or suggests new ones, `:improve` rewrites one, `:ready` checks whether one is ready to start, `:hints` looks at a pull request before your review, `:split` says how a big one could become several, `:answers` prepares answers to the comments in your own, `:report text` turns your report into sentences, `:demo text` writes your slides, and `:rules` suggests rules for a repo from its review comments. They use Claude Code, GitHub Copilot CLI or OpenCode, and Codex only if you name it.

## What is stored, and where

| What | Where |
|---|---|
| Your settings, with your Jira site and email, or the repos and the Project whose issues you see, but without tokens | `~/.config/cruisectl/<profile>.toml` |
| Your Jira token, and your GitHub token if you gave cruisectl one | The keyring of your system |
| Reports that you save | Where you say, as a normal file that only you can read. No logout deletes it |
| Everything else | `~/.local/share/cruisectl/<profile>/` |
| The socket of the engine | `$XDG_RUNTIME_DIR/cruisectl/<profile>/` |

These are the places on Linux, and [macOS has others](macos.md#files). `<profile>` is `default`, unless you chose another one with `--profile`. The demo uses `demo`.

The data folder is open only to your user, but nothing in it is encrypted. It contains:

- `cruisectl.db`: the saved board, pull requests and pipeline runs, your notes on lines of code and reviews that you haven't sent, how far you have looked at pull requests, whether notifications are muted, what an AI said about your issues and pull requests, what you answered when a repo suggested a setup, the end of what the last run of the setup and the tests from `:repos` has printed, and a log of every change you made and of what you asked an AI for, without the texts. It also keeps the review comments about code that it read in a pull request for you, for an agent or for prepared answers, and who wrote or changed them. With a comment of a bot, it keeps the names of the pull request's author and of everybody who wrote there before, since a bot can repeat their words. Of each pull request that it read for this, also of one without such comments, it keeps which issues the pull request has named. When cruisectl forgets an agent's work, it also keeps what its own reviewer found in the code. If it said for that issue that your code goes to no AI service, it notes this for the pull request of the work, also for one that it never read, and for each one that has named the issue. It also keeps the key of the issue and the address of its Jira, since the issue can get another key. An AI can suggest rules for a repo from all of this. cruisectl keeps its last suggestions for each repo, those that you didn't want, and when it last looked by itself, until you run `cruisectl logout github` or somebody else logs in. It deletes these comments and findings after about a year. What it keeps of a pull request goes once it has no comment or finding of it any more and hasn't read it for about a year. The key of such an issue goes after about a year too, once nothing of any pull request is kept here any more. `cruisectl logout github` deletes all of this at once. Until that logout, an older copy of the database can still have them. The findings also stay with an agent's work as long as it is on your list, even after the logout, and in older copies until `cruisectl logout jira` deletes these. About agents that work by themselves, it also keeps what they planned and said, what you told them, what their last run of the tests and the setup has printed, and how their work on each issue went: the key of the issue and your Jira site, the repo, the agent and its model, times, prices and why it stopped. The record also has what they noticed outside of their issues. This record stays, also after a logout, but you can delete what they noticed with `x` in `:noticed`, and what you made an issue of is deleted too. An upgrade can leave an older copy beside it. If you [go back to an older version](reference.md#updates), the newer database stays as `cruisectl.db.newer`. No logout deletes this newer database, so delete it yourself.
- `logs`: the last seven log files. They can contain names, paths and error messages, but cruisectl removes the tokens it knows.
- `drafts`, `comments`, `edits`, `editing` and `editing-comments`: texts that aren't sent yet.
- `git`, `work`, `fixes`, `agents` and `trash`: copies of your repos, and the folders in which agents work. Those in `fixes` are for a single comment on a pull request, and are deleted at once when nobody needs them any more. A work folder [goes to the trash](work-folders.md#finished-work-folders) a week after its pull request was merged, unless there is anything only in it. Removed work folders stay in the trash for at least two weeks. After that, cruisectl deletes them when the engine starts, unless something in them has changed or their repo isn't in your settings any more.
- `agent-homes`: the logins of agents and their conversations. **These logins are plain files, not entries in the keyring.** Beside each conversation, a file named `had-logins` has checksums of the logins it had, so that cruisectl can recognize them. The conversations can contain your code and the output of commands. cruisectl keeps them so that you can go on with an ended agent of Claude Code, and doesn't delete them. Only of a program that cruisectl no longer supports, it deletes the logins and the conversations.
- `read-only`: copies of files of pull requests that you opened in your editor. While the engine runs, it deletes them after about a day. All of them go when you run `cruisectl logout github`.
- `trials`: pictures that an agent took while it [tried the app](try-the-app.md). They can show what your `copy_files` let the app show, so cruisectl doesn't send them to GitHub or Jira, and refuses a commit or a push with one of these files. It can't recognize one that an agent has changed first. If you open one, the program that your system uses for pictures gets it. They are deleted together with the work, and from then on cruisectl doesn't recognize a copy that is still on a branch.
- `agent-temp` and `ai`: temporary files. If you use Copilot to write issues, its login can be in `ai/copilot`, or in your keyring.
- `last-crash.json`: when and where in its code the window of cruisectl crashed the last time, and its version. It has no text from Jira, GitHub or an agent, and is only for [`cruisectl bug-report`](reference.md#report-a-problem).
- `panes.json`: which panes you have open.
- `ai-consents.json`: which AI may get your texts.
- `agents-without-sandbox`: only on macOS, the warning about agents that you have agreed to.
- `ai-rejected.json`: titles that an AI suggested and you didn't want.
- `jira-not-now`: that you don't want to be asked about Jira at the start.
- `engine.lock` and `run`: what the engine needs to run.

## What agents can read, change and reach

**On macOS, none of this limits an agent:** the ones that you start in a terminal can read, change and reach everything that you can, also your logins. [Agents on macOS](macos.md#agents) says more.

On Linux, every agent runs in a sandbox, which needs bubblewrap. Without a working sandbox, no agent starts. This holds for all of them:

| | |
|---|---|
| **Reads** | The issue with the titles of its subtasks and linked issues and the names of its attachments, but not the text of its comments. The names and email addresses that your commits in this repo carry. All files in its work folder, also those that Git ignores. The whole history of the repo with all branches. The programs of your system, some files in `/etc`, and the folders you name under `tools` |
| **Changes** | Its work folder, a Git folder of its own and its temporary files |
| **Reaches** | The service of its AI, or one model of Ollama on your computer, and the servers you name under `package_servers` |
| **Doesn't see** | The rest of your home folder, your SSH keys, your keyring, your Jira and GitHub tokens, the other programs that are running, their Unix sockets, such as the one of Docker, and your local network |

An agent can read its own login, because it needs it to work. cruisectl keeps its file tools away from it, but a command that the agent runs can still read it.

Agents in a terminal ask before they change files or run commands, with [some exceptions](agent-in-a-terminal.md#what-it-asks-you). Don't rely on these questions to protect your data: they help you to follow along. What limits an agent is the sandbox.

No agent gets your logins for Git. The commits of an agent in a terminal stay on your computer until you push them, with your own Git or with `p` in `:agents`. `p` fetches the branch and pushes it after your yes. Before that, it looks whether a login that any of your agents had is in there, or a picture of a [trial of the app](try-the-app.md) that it still has, and stops if it finds one or can't tell.

The programs that write and check issues don't run in the sandbox, so cruisectl can't limit what else they contact. They start in an empty folder and don't get your code. All but Codex start without tools. The same programs look at pull requests, suggest how to split them, prepare answers to comments and suggest rules for a repo. Only for the first three do they get code from its files. For `:hints` and `:split`, it's the changed lines with those around them, and the names of the files. For `:answers`, it's the lines that the comments are about, with those around them, and the names of their files.

- **Their login** is the one that you already have for them. Copilot gets a folder of its own to log in, but it can also use the login of `gh`.
- **Codex** always keeps a few tools. None of them can change a file, run a program or reach the internet, and cruisectl hides your files from them. A text in an issue or a pull request could still trick Codex into looking at files of the system, such as those in `/usr`. If your company or a newer Codex has switched on a tool that cruisectl switches off, nothing is sent. Codex also reads the instructions in your `~/.codex/AGENTS.md` and sends them to its service.

A shell that you open with `:shell` is your normal shell. It can do what you can do.

### Agents that work by themselves

After you hand over an issue, an agent works on it without asking before each command. Besides reading, cruisectl uses your logins only for this:

- **It moves the issue in Jira** to where work in progress is on your board, as soon as you have handed it over. The form says so and lets you turn it off.
- **It pushes** the agent's branch with the login of your Git, never the main branch. With `ask_before_push = true` for the repo, you see the commits first. Before each commit and each push, it looks whether a login of the agents is in there, and stops if it finds one or can't tell.
- **It opens a pull request**, always as a draft, and keeps its own part of the text up to date. It changes the title at most once, and only if a check refuses it. The text names your login on GitHub, the agent, and what the tests, the reviews and the agent say. If everybody can see the repo, it [leaves out the texts of the issue](agent-pull-requests.md#what-the-pull-request-says-about-the-story), unless you set `public_story`. With `story_key = false`, it leaves out the key of the issue too, in every repo.
- **It starts some checks again**, such as those that GitHub cancelled or that never finished.
- **It asks Copilot on GitHub for a review** if you set `copilot_review`. With this request it only sends which pull request it is and how thorough the review should be. Copilot then reads the pull request at GitHub, where the rules of GitHub apply.

It never merges and never approves anything, asks no colleague for a review and answers no comment. Only you send a pull request to your team.

More than one agent sees the code: one plans, builds and repairs, and another one reviews. The form names both before you start. Besides what the table above says, they get:

- **To check whether the issue is ready:** the comments of the issue.
- **To plan, build and repair:** what you wrote to the agent, your notes on lines that you give it, the command for the tests and what a failed run has printed. If something on the pull request has to be repaired, also the comments of AIs there with the answers of people, the comments of colleagues that you hand to the agent, what the reviewer has found, what an agent has found while it tried the app, with its pictures, and parts of the logs of failed checks.
- **To review the plan:** if the issue has several criteria, the reviewer gets the issue, the plan and the planned checks before anything is built, unless the form said that no checks are planned.
- **To find its way in the repo:** whoever plans, and whoever reviews the plan, gets the list of files that matter for the issue, if an agent before it has made one. If this list comes from the plan, it says why each file matters, and that can have words of yours in it.
- **To review the pull request:** the title, the text and the changes of the pull request, the result of the tests, what earlier reviews and AIs have found, and why the agent or you rejected some of it. If checks were planned for the criteria, it gets these too, with what it had against an earlier one. Such a check can have words of yours in it, if you wrote it or if an agent made it of your answer.
- **To try the app:** if your settings have a [`start`](try-the-app.md) for the repo, the issue, its criteria, and what earlier trials have shown, with why the agent or you rejected some of it. The app runs beside this agent with your `copy_files`, so the agent can read them and all that the app shows.

cruisectl hides the logins that it has itself in these texts, in the issue and in what you write to an agent in a form. In the texts and in the issue, it also puts `(hidden)` in the place of tokens, keys and logins in forms that it knows. An agent in a terminal gets the issue in the same way. All else that you write to an agent in a form goes out as it is, so cruisectl asks you first if a secret seems to be in there. In your notes on lines, your reasons and the checks that you write, it hides the secret instead. It asks you before it sends such a note, but not for a reason or a check. A password in an ordinary sentence isn't found, and nothing is hidden in the files of the repo, in changes of them, in the names of its tests and in the pictures of an app.

## What is sent to whom

| To | What | When |
|---|---|---|
| Your Jira site at `atlassian.net`, or `api.atlassian.com` | Your email and token, what cruisectl asks for, and your changes. If you make an issue of what an agent noticed, the form shows you its words first, and they go to Jira when you create the issue | While the engine runs, and when you run `cruisectl setup` or `cruisectl login` |
| `api.github.com`, or the API of your company's `ghe.com` address | The token of `gh` or your own, what cruisectl asks for, and your changes | The same, if a repo is on GitHub or your issues are there |
| The file server to which GitHub sends cruisectl for the log of a run | The request for the log, without a login | When a log is read |
| The remote of your repo | What Git needs to fetch or push, or to ask which branch is the main one, with the login that your Git has | It fetches when you start an agent for an issue that has no work folder yet, and each time cruisectl prepares the question of an AI that looks for rules for the repo. If cruisectl has no copy of the repo yet, it makes one first. It asks once after each start of the engine, as soon as it needs the repo for an agent. For an agent that works by itself, cruisectl also pushes the branch there, and fetches again while the work goes on. While there is a [finished work folder](work-folders.md#finished-work-folders), it also fetches after each start of the engine and once a day |
| The service of the AI, through its own program | For `:ai` with a note, the note and your template. For `:ai` without one, titles of the issues on your board, the text of the epic you are in, if there is one, the texts of two issues, and suggestions that you didn't want. For `:improve`, your note, your template, and the title and description of the issue. For `:ready`, the issue with its comments, the names of its attachments, and the titles of its subtasks and linked issues. For a look at a pull request with `:hints`, its title, its text, its changed lines with those around them, the names of its files, and the title, description and criteria of its issue. For a suggestion on how to split one with `:split`, the same and how many lines the repo allows. For answers to comments with `:answers`, the title and text of your pull request, its comments, the lines that they are about with those around them, and the names of their files. For rules for a repo in `:rules`, up to 200 of the review comments that cruisectl keeps, with the names of the files that they are about and the numbers of their pull requests, the texts of `CLAUDE.md`, `GEMINI.md` and `AGENTS.md` in this repo, and suggestions that you didn't want, but not who wrote a comment. For `:report text`, the [entries of the open page](#a-report-as-text). For `:demo text`, the goal of the sprint, and [the stories that have a slide](#slides-for-a-demo). For an agent, whatever it reads, and your notes on lines that you give it. With a [model on your computer](#only-models-on-your-computer), this stays there | When you use them. An AI also looks for rules by itself if you have set [`rules_after`](pull-requests-with-ai.md#look-for-rules-by-itself) |
| `models.dev` or `models.opencode.ai` | OpenCode's own request for a list of AI models, without any of your texts | When OpenCode answers `:ai`, `:improve`, `:ready`, `:hints`, `:split`, `:answers`, `:report text` or `:demo text`, or suggests rules for a repo in `:rules`, unless it uses a model of Ollama on your computer |
| `api.anthropic.com` | The access token of the agents' login for Claude Code | When this login has changed while an agent ran |
| `github.com`, through your browser | A report about a problem | When you choose in `cruisectl bug-report` to open the form for a new issue |
| Your desktop, on the same computer | A notification such as "PAY-1: claude asks you" or "PAY-1: a colleague commented", or with the name of the repo if there is no issue, such as "pay#88". Without names of people or any text of an issue. Your desktop can show it on the lock screen or keep it | When an agent or a colleague needs you or a pipeline fails, unless you turn that off |

The request to `api.anthropic.com` is a check by cruisectl itself. Claude Code can renew its login while it works. Before cruisectl keeps the new one, it asks Anthropic which account it belongs to, so that an agent can't swap your login for another one. The address it asks, `/api/oauth/profile`, isn't in Anthropic's public documentation.

These are the services that agents reach:

- Claude Code: `api.anthropic.com` and `platform.claude.com`
- OpenCode: one of `api.anthropic.com`, `api.openai.com`, `opencode.ai` and `openrouter.ai`, depending on the model you choose
- OpenCode with a model of Ollama: only this model, on your computer
- Codex: `api.openai.com`
- Antigravity CLI: `generativelanguage.googleapis.com`
- GitHub Copilot CLI: `api.github.com`, `api.githubcopilot.com`, `api.individual.githubcopilot.com`, `api.business.githubcopilot.com` and `api.enterprise.githubcopilot.com`

`:report` asks Jira and GitHub what you did on some days when you open it or press `R`. While it is open, it asks again by itself if somebody else logs in, or if the connection to the engine broke before the answer came. For that, Jira gets the ID of your account and the dates. cruisectl looks through the stories of your board's projects that changed since then, with their history, comments and logged time, also those of other people, and shows only what is yours. On GitHub it does the same with the pull requests, commits and deployments of the repos in your settings. The report isn't stored and goes to nobody, unless you copy it, save it in a file or let an AI [turn it into text](#a-report-as-text).

`:demo` asks at the same moments. From Jira it reads the stories of the sprint with their descriptions, and after the end of the sprint also when their status changed. For days instead of a sprint, it reads the descriptions of finished stories on your board. From GitHub it reads which pull requests anybody merged in that time in the repos in your settings. Which stories agents worked on comes from your computer. The slides aren't stored and go to nobody either, unless you copy them or save them in a file. For a PowerPoint file, Pandoc gets their text and pictures on your computer, but none of your logins.

cruisectl adds a hidden mark with a random number to the issues, comments and logged time that it creates in Jira, and to comments that it edits. With it, cruisectl can find them again if the answer of Jira gets lost. Issues on GitHub and comments on them get no mark. If GitHub's answer gets lost, cruisectl looks for a new comment of yours with the same text, or for a new issue of yours with the same title and text.

`cruisectl bug-report` shows you a [report about a problem](reference.md#report-a-problem) and sends nothing by itself. If you open the form with it, GitHub gets the report as part of the address, even if you don't submit the form. It only becomes public when you submit it.

## What each login can do

- **Jira:** a token without scopes can do everything that you can do in Jira. cruisectl reads your board, for `:report` the history and the logged time of issues in its projects, and for `:demo` the stories of a sprint with changes of their status. It moves, ranks, creates and edits issues, writes comments, logs time and changes sprints when you tell it to. An issue that you make of what an agent noticed is also linked to the issues that the agent worked on. If you undo the creation of an issue, it deletes that issue.
- **GitHub:** a classic token with `repo` can read and change all repos that you can, and so can most logins of `gh`. cruisectl uses it to read pull requests, commits, runs, deployments and logs, to look whether a repo of your settings suggests a setup when you start an agent, to read the guides for agents and the rules of the main branch when you open `:repos` or the form before the start of an agent, and for what you do there, such as a review, a merge or a rerun. If your settings have [`[issues]`](setup.md#issues-on-github-instead-of-jira), cruisectl also reads the issues of the repos and the Project that you name there, with their comments, and which issues a pull request closes. It writes comments on issues and edits yours when you tell it to. When you create an issue, it reads the issue types of the repo, the labels that you name and who can be assigned, and puts the issue onto your Project if you use one. It asks first if the repo is public. When you move an issue to another column, it changes the status of the issue or its field in your Project, or closes or reopens the issue. Before a move on a Project, it also asks which Projects the issue is in, up to 100, and what it has there in the field "Status". If your settings name a Project, it asks the same when you open the form that sends a pull request to the team. When you change the order or the sprint of an issue, it changes its place in the Project or its field for the sprint. Before that, it reads the order of the whole Project. When you edit an issue, it changes only what you changed: the title, the text, the labels, the assignee, or the estimate in your Project. Around that, it reads the issue with the last versions of its text and who wrote them, and who can be assigned. It can't delete issues, and starts no agent for one.
- **Git:** fetching uses the login that your Git already has. cruisectl doesn't store it.
- **Agents:** they have a login of their own, which you make when you start the first one. Claude Code uses your account, OpenCode, Codex and Antigravity CLI an API key, and GitHub Copilot CLI a token of GitHub. All of GitHub's API is open to Copilot, and an agent could read this token, so it should only have the permission "Copilot Requests". cruisectl never gives an agent the login that it uses for GitHub itself. Work done with it counts towards your usage there. A model on your computer needs no login.

[Setup](setup.md) names the scopes for tokens.

## How to limit agents

In your [settings](repos.md#what-agents-and-tests-can-reach):

- `agents` names the programs that may see the code of a repo, and their model, such as `["claude: opus"]`. Claude Code, Codex, Antigravity CLI and GitHub Copilot CLI also work without a model there, OpenCode doesn't. Each repo has its own entry. In a repo without one, no agent gets the code. If you start one there, the form asks you first. It says what the agent would see and who gets that, and a yes adds the agent to `agents` until you delete it there.
- `tools` and `package_servers` are empty unless you fill them. Name only folders without secrets, and only servers you trust.
- `copy_files` names files that Git ignores and that the tests of a repo need, such as `.env.test`. cruisectl copies these files into the work folder before an agent starts in a terminal or begins to build by itself, and to where the tests of the second one run. If your settings have a `start`, they are also copied to where an agent [tries the app](try-the-app.md), and that one can be of another service. If you run the tests of a repo from `:repos`, they are copied for that run too. It is empty unless you fill it. Agents can read what is in these files, so name none with a login that matters. cruisectl never commits or pushes them, but an agent in a terminal could commit one. Once it has ended, its entry in `:agents` warns you, so look there before you push. Both only work [as far as cruisectl can recognize the files](repos.md#prepare-a-repo).
- `programs = []` under `[ai]` turns off the programs that write and check issues, look at pull requests, suggest how to split them, prepare answers to comments, suggest rules for a repo, and write the text of a report or slides.
- `agents` also counts for titles. An agent and `:ready` get the titles of the subtasks and linked issues of an issue, and those can belong to another project or repo. If its `agents` don't allow the program, cruisectl leaves the title out and tells the program so. For a project or repo that your settings don't know, it does the same as soon as one of your repos has `agents`. `:ai` without a note leaves out such issues altogether, and says no for an epic of such a project. If an issue has moved to another project, the `agents` of both projects count.
- `notifications = false` at the top turns off notifications.

Before an AI program gets texts from your Jira account, or issues from GitHub, for `:ai`, `:improve` or `:ready`, cruisectl asks you and names the service. It remembers your yes, separately for writing, improving and checking. If Ollama doesn't say where a model runs, cruisectl asks each time. If the first program in your settings doesn't work, it asks again each time before it uses another one.

cruisectl also looks in these texts for tokens, keys and logins in forms that it knows. In what `:ready` sends, and `:ai` without a note, it puts `(hidden)` in their place. In what `:ready` sends, it also hides the logins that it has itself. Before `:improve`, and before `:ai` with a note, it asks you instead and says where the secret seems to be, because the issue would lack what is hidden. If you say yes, the text goes out as it is. A password in an ordinary sentence isn't found.

Before an AI program looks at a pull request, suggests how to split it, prepares answers to its comments, or suggests rules for a repo, cruisectl asks you as well, separately for each of the four:

- Only a program that `agents` allows in every folder of the repo may do it. It also has to be allowed for the projects of all issues that the pull request names, and of those that the texts name which the AI gets with it: the issue of the pull request, the comments and the lines of code. In code, a number such as `#7` counts only with the name of its repo. An issue in a repo that your settings don't know counts only if it is the issue of the pull request, since the AI gets no text of the others. Until cruisectl has read your board for the first time, it can't tell which one that is, so all of them count. For rules, it has to be allowed for all projects in `jira_projects` of the repo's folders, for those of the issues that the pull requests of the comments name, and of those that the comments or the rules of the repo name. An issue that such a pull request names counts also if your settings don't know its repo, since cruisectl can't tell any more which one it was about. A comment doesn't count if cruisectl doesn't know what its pull request names.
- Your yes counts for all repos that let this program see their code. As for issues, cruisectl asks each time if Ollama doesn't say where a model runs, and before it uses another program than your first one.
- cruisectl leaves out files that look like a key or a login and hides what looks like a token, but it doesn't recognize every password.
- In these comments, and in the title and the text of the pull request beside them, cruisectl replaces your login and those of colleagues who have commented, after an `@`. Other names stay.
- For rules, only your own comments count, those of people who may change the repo, and those of cruisectl's own reviewer, of Copilot and of the AIs that you name in `ai_reviewers`. GitHub tells cruisectl who may change the repo, usually once you have said yes. It is asked before that if the allowed programs depend on which comments count. With `rules_after`, cruisectl also asks it without you, but only once you have said yes to an AI for rules, and at most once in 24 hours for each repo. The names of the others in the texts of the comments stay.
- What it says about a pull request stays on this computer, with the lines of code that its hints are about and those beside them, unless one of these looks like it has a secret, until the pull request is closed or gone, or somebody else logs in. cruisectl keeps only the last 100 of each kind.

### A report as text

With `:report text`, an AI program turns the open page of the report into sentences. It gets the keys and titles of the stories, and for each entry what was done and the title of the commit or pull request. This also names repos, commit IDs, statuses, environments and which agent did it. After `:report client`, it only gets what a client sees. It never gets hours, how long agents ran, dates, links, code, descriptions or comments.

- cruisectl asks you before the first time and names the service. This yes is separate from the others, and the same exceptions hold: it asks each time if Ollama doesn't say where a model runs, and before it uses another program than your first one.
- What looks like a token, a key or a login is hidden before the page is sent.
- The text stays in the open window. It isn't stored and goes to nobody, unless you copy it or save it in a file.

### Slides for a demo

With `:demo text`, an AI program writes the texts of your slides. It gets the goal of the sprint, and the title, the description and the criteria of each story that has a slide, as Jira or GitHub has them now. If you keep the text of a slide, its story isn't sent. The program never gets comments, attached files, pull requests or code, and cruisectl doesn't say who built something. In the description, cruisectl replaces the names of people who are mentioned after an `@`. Other names stay.

- cruisectl asks you before the first time and names the service. This yes is separate from the others, with the same exceptions as for [a report](#a-report-as-text).
- What looks like a token, a key or a login is hidden before the stories are sent.
- The texts stay in the open window. They aren't stored and go to nobody, unless you copy the slides or save them in a file.

### Only models on your computer

[Ollama](https://ollama.com) is a program that runs models on your computer. cruisectl uses it through OpenCode, so you need both. Let one of its models be the only entry in `programs`, and in `agents` of every repo that has any:

```toml
[ai]
programs = ["opencode: ollama/<model>"] # for :ai, :improve, :ready, :report text, :demo text and pull requests

[[repos]]
path = "~/work/web"
jira_projects = ["PAY"] # the Jira projects of this repo
agents = ["opencode: ollama/<model>"] # who may see the code
```

- **Agents:** before each start, cruisectl asks Ollama where the model runs, and refuses one that runs on the internet. For an agent that works by itself, it does so before each step. Before the start, the form says: "As far as Ollama says, cruisectl sends your code to no AI service." For an agent that uses a service, it names the service instead, such as: "Your code goes to OpenAI." If the first sentence is missing, some of your code goes to a service, or Ollama hasn't confirmed where the model runs. The servers under `package_servers` can still receive data, so leave that empty. If you change these settings, agents that are already running in a terminal go on with the AI they started with.
- **Agents that work by themselves:** if the form said that your code goes to no AI service, that holds until the work on the issue ends, also for the agent that reviews and if you change your settings. Copilot isn't asked for a review then, even with `copilot_review`. If your settings name a service for a later step, nothing is sent, and cruisectl asks you what to do. The pull request still goes to GitHub.
- **`:ai`, `:improve` and `:ready`:** cruisectl asks Ollama here too, before it asks you and again before each text. The question says where the model runs, or that nobody knows it. If a repo allows only models of Ollama in `agents` and names its Jira projects in `jira_projects`, as above, cruisectl sends the issues of these projects only to a model on this computer. A model whose tag is `cloud` or ends in `-cloud` in `agents` lifts this limit. cruisectl has to rely on what Ollama says. To turn off the models on the internet in Ollama itself, set `OLLAMA_NO_CLOUD=1` for it and start it again, as [its documentation](https://docs.ollama.com/faq) says. Without this setting, Ollama also connects to ollama.com by itself, for example for a list of models. If your settings of OpenCode or `OLLAMA_BASE_URL` name an address for Ollama, the question before the first use shows it.
- **Issues on GitHub:** they need no `jira_projects`. What `agents` says for a repo counts for its issues too. If your settings don't say which repo an issue belongs to, the `agents` of all your repos count for it: a program has to be in each of these lists, and if one list has only models of Ollama, the issue goes to no model elsewhere. That is so for a repo that isn't under `[[repos]]` and for one that has a new name on GitHub, and without `github` also if the folder is missing or its remote is a fork. So add each repo whose issues you see, and give it `github`. If a repo has several folders, give each of them `github`, since a missing one doesn't count without it. A repo without `agents` sets no limit.
- **Looks at pull requests, suggestions on how to split them, answers to comments and rules for a repo:** the same check, before the question and each time. With only models of Ollama in `agents` of one of the repo's folders, or of a repo of the issue's project, the code and the comments go to no model elsewhere. An issue that is only named, in the pull request or in the texts that go along with the code, counts as well, unless your settings don't know its repo. The code also goes to no model elsewhere if you handed any of these issues over to an agent that works by itself, whatever its repo, and cruisectl said then that your code goes to no AI service. For rules, one such issue in the repo is enough. An agent that you start in a terminal gives no such promise. The promise ends when the issue goes from the list of the agents' work: when you take it off, or 30 days after it's done. For rules, it goes on for the comments and findings that cruisectl still has by then from pull requests of this issue, until it deletes them. If the issue of the pull request has moved to another project, the settings of both projects count, and the promise holds under the old and the new key. If cruisectl can't tell which issue it is, this goes for each one that the pull request names. For rules, it always does. cruisectl asks Jira or GitHub for the key, and if there is no answer, it sends nothing.
- **`:report text`:** the same check, before the question and each time. If any repo or issue on the page, or an issue that one of its pull requests or titles names, allows only models of Ollama, or if you handed one of them over with that promise, the whole page goes to no model elsewhere. That is so too if the issue has another key by now: cruisectl asks Jira or GitHub about the issues with that promise, and if there is no answer, it sends nothing. If a pull request names many issues of GitHub, the first 100 count. If cruisectl couldn't read which issues a pull request names, the limits of all your repos count. They also count for an issue that a pull request closes in a repo that your settings don't know, but not for one that is only mentioned.
- **`:demo text`:** the same check, before the question and each time. If the project or repo of any story with a slide, or of an issue that such a story or the goal of the sprint names, allows only models of Ollama, or if you handed one of them over with that promise, none of the stories goes to a model elsewhere. That is so too for a story that has moved to such a project. The limits of all your repos count for a story in a repo that your settings don't know, but not for an issue there that is only mentioned.

cruisectl still talks to Jira and GitHub. If you ask Copilot on GitHub to review a pull request, GitHub's AI service gets that code, whatever you set here.

`cruisectl models` only prints how to choose a model. It looks at nothing on your computer and asks nobody. If you download a model with `ollama pull`, Ollama gets it from its own servers, and these then know which model you chose.

[Choose a model for your computer](agent-programs.md#choose-a-model-for-your-computer) says what to look for in a model for agents.

## How to delete everything

1. Save the work of agents that you want to keep. Commits that you haven't pushed may exist only in the data folder.
2. Run `cruisectl logout jira` and `cruisectl logout github`. This removes the tokens of cruisectl from the keyring. Deleting the folders alone doesn't.
3. Run `cruisectl stop`. It also ends agents and shells that are still running, and asks you before that.
4. Delete the settings, the data folder and the folder of the socket. If you use several profiles, do all of this for each one, with `--profile <name>` behind the commands. For the demo, stop it with `cruisectl stop --demo` and delete its folders.
5. Delete the tokens and API keys where you made them. `logout` only removes them from this computer.

The login of `gh` stays, and so does a login that Copilot has put into your keyring. cruisectl doesn't touch either.

A logout alone deletes less. Each of the two also deletes what an AI said about pull requests, such as answers to comments that you haven't sent:

- `cruisectl logout jira` deletes the Jira token, the saved board and the older copies of the database.
- `cruisectl logout github` deletes the GitHub token, the saved pull requests, runs, issues and review comments, the rules that an AI suggested from them, what the tests from `:repos` have printed, also in older copies of the database, and the read-only copies of files for your editor.

Everything else stays, such as a newer database that you put aside, drafts, your notes, the log of your changes, and the folders, logins and conversations of agents.

What you sent to Jira, GitHub and the services of AIs stays there. OpenCode 2 also keeps the texts from `:ai`, `:improve` and `:ready`, and all that it got for looks at pull requests, for suggestions on how to split them, for answers to comments and for rules, such as code, comments and the title and text of the pull request, in its own folder, usually `~/.local/share/opencode`. No logout deletes them.

## Known limits

- What an agent reads can go to the service of its AI, unless its model runs on your computer. cruisectl can't take it back, and the rules of that service apply.
- Every server that an agent can reach can receive data. Somebody who tricks an agent, for example with a text in an issue, could make it send your code or its own login to their own account at that service. cruisectl limits the servers, but can't see what is sent to them.
- If a repo has a `.claude/settings.json`, it can allow Claude Code to do things without asking.
- Your company can set rules for Claude Code in its account. cruisectl can't check them before the start. The sandbox still holds.
- `:ai`, `:improve`, `:ready`, looks at pull requests, suggestions on how to split them, answers to comments and rules for a repo have no sandbox. Hooks that your company sets for these programs can still run and see the texts, and the code of a pull request. What your company sets for Codex in its account can count too, and cruisectl only knows of it what Codex says about its tools.
- cruisectl looks for the logins of the agents before it pushes, but it only finds one that is written out as it is. An agent could have changed its form.

If you find a mistake here or a way around these limits, please [report it](../SECURITY.md).
