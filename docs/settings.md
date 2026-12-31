# Settings

All settings in one place. `cruisectl setup` writes the first ones for you, and none of the others is needed to start.

They are in `~/.config/cruisectl/default.toml`. With `--profile work`, the file is called `work.toml`. [On macOS](macos.md#files), it is in another folder. If a setting has a mistake, cruisectl names its line.

A file can look like this:

```toml
mouse = true # settings without a table come first

[jira]
site = "example.atlassian.net"
email = "alex@example.com"
board = 42

[[repos]]
path = "~/work/web"
jira_projects = ["PAY"]
agents = ["claude"]
setup = "npm ci"
test = "npm test"

[loop]
dollars = 10
```

## At the top of the file

| Setting | What it does | Without it |
|---|---|---|
| `mouse` | `false` turns the mouse off | on |
| `leave_terminal` | The key that ends typing in [a terminal](terminals.md), such as `"f9"` | `Ctrl+q`, or `F12` in Zellij |
| `notifications` | `false` turns all [notifications](notifications.md) off. To choose, use the table `[notifications]` instead | on |
| `continue_after_limit` | `true` lets Claude Code in a terminal go on by itself [after a usage limit](agent-in-a-terminal.md#usage-limits) | `false` |
| `demo_template` | A PowerPoint file with the look of your [slides](reports.md) | the look of Pandoc |

## `[jira]` or `[issues]`

A profile has one of them, because it shows one board. [Setup](setup.md) says how to connect them.

| Setting | What it does |
|---|---|
| `site` | Your site, such as `"example.atlassian.net"` |
| `email` | The email address of your account in Jira |
| `board` | The number of your board. The setup finds it |

For `[issues]`, which shows [issues on GitHub](github-issues.md):

| Setting | What it does |
|---|---|
| `repos` | The repos with your issues, such as `["shop/pay", "shop/web"]` |
| `project` | The owner and number of your Project, such as `"shop/7"`, if you use one |

## `[github]`

| Setting | What it does | Without it |
|---|---|---|
| `login` | `"own"` uses only your token, `"gh"` only the login of gh | gh first, then your token |
| `user` | Refuses every other login | any login |
| `host` | The address of GitHub Enterprise Cloud, such as `"example.ghe.com"` | `github.com` |
| `ai_reviewers` | Accounts that are an AI, beside all bots, and bots [that you trust](agent-checks.md#when-cruisectl-asks-you-first) | none |

## `[[repos]]`

One such table for each folder of a repo. Only `path` is needed.

### The repo

| Setting | What it does | Without it |
|---|---|---|
| `path` | The folder | |
| `github` | The repo on GitHub, such as `"shop/pay"`, if the remote of the folder is another one | the remote |
| `jira_projects` | The projects whose stories belong here, such as `["PAY"]` | none |
| `templates` | [Templates for new stories](stories.md#new-stories), one file for each work type | those of Jira |
| `ai_stories` | `"create"` or `"draft"`: whether [`:ai`](stories-with-ai.md) creates a story at once or shows you a draft | `"create"` |
| `quick_environments` | Deployments to these [need only a yes](setup.md#connect-github) | you type the name |
| `rules_after` | After how many new comments an AI [looks for rules](pull-requests-with-ai.md), at most 200 | `0`, which is off |

### Agents

| Setting | What it does | Without it |
|---|---|---|
| `agents` | Who may see the code, such as `["claude", "codex"]`. [Agents and their models](agent-programs.md) says how to name a model | no agent |
| `agent` | The one of them that is chosen first | the first one that can start |
| `reviewer` | The agent that [reviews the change](agent-checks.md#who-reviews) | another one, if you allow several |
| `plan_checks` | `false` builds stories [without planned checks](agents.md#planned-checks), unless you choose otherwise | `true` |
| `memory_gb` | How much [memory](memory.md) an agent, the setup or the tests may take | depends on what is free |

### Setup, tests and the app

| Setting | What it does | Without it |
|---|---|---|
| `setup` | A command that [installs what the tests need](repos.md#prepare-a-repo) | nothing is installed |
| `setup_minutes` | How long it may take, up to 120 | `15` |
| `copy_files` | Files that Git ignores and the tests need. **Agents can read them** | none |
| `test` | What has to pass [before anything is committed](agents.md#the-tests) | nobody tests |
| `tools` | Folders with programs in your home folder that [agents and tests need](agents.md#programs-in-your-home-folder) | none |
| `package_servers` | Servers that [agents and tests can reach](repos.md#what-agents-and-tests-can-reach). **They can also receive data** | none |
| `local_port` | A port of this computer that tests can reach | none |
| `localhost_on_macos` | `true` [opens all servers on your Mac](macos.md#agents) to agents and tests, and theirs to your network | `false` |
| `start` | Starts the app, so that an agent [tries it](try-the-app.md) | nobody tries it |
| `ready` | The address that answers once the app is ready | a few seconds after the start |
| `try_minutes` | How long setting up, starting and trying the app may take together, from 5 to 120 | `20` |

### Branches and pull requests

| Setting | What it does | Without it |
|---|---|---|
| `branch` | The names of new branches | `"{type}/{key}-{title}"` |
| `ask_before_push` | `true` shows you the commits before anything is pushed | `false` |
| `pr_title` | The titles, such as `"{type}: {title} ({key})"` | as the repo has them |
| `pr_template` | The template, such as `"docs/pr.md"`, if the repo has several or keeps it in an unusual place | the one of the repo |
| `copilot_review` | `"lite"` or `"balanced"`: [Copilot on GitHub](agent-checks.md#copilot-on-github) reviews too. **Each review can cost money** | `"off"` |
| `public_story` | `true` [tells about the story](agent-pull-requests.md#what-the-pull-request-says-about-the-story) even if everybody can see the repo | `false` |
| `story_key` | `false` [leaves the key out](agent-pull-requests.md#leave-the-key-out) of branches, commits and pull requests | `true` |
| `review_column` | The status or the column where stories [wait for the team](pull-requests.md#from-a-branch-to-a-merge) | cruisectl looks for it |
| `most_lines` | A change with more lines is too big for one pull request. `0` turns this off | `400` |

For `{type}`, bugs get `fix`, and most others `feat`. Write `{key:lower}` in `branch` if the repo only takes lowercase names. A title that is too long is cut at a word.

`most_lines` counts the added and the removed lines, without files whose names say that a program has written them: lock files such as `Cargo.lock`, everything that ends with `.min.js`, `.min.css` or `.snap`, and what is in a folder `__snapshots__`.

### A repo in several folders

These settings come from one folder: the one with the project of the story in `jira_projects`, or else the first one.

- `setup`, `setup_minutes`, `copy_files`, `test`, `tools`, `package_servers`, `local_port`, `localhost_on_macos` and `memory_gb`
- `start`, `ready` and `try_minutes`
- `branch`, `pr_title` and `pr_template`

If that folder is missing, for example because its disk isn't connected, nothing goes on with the settings of another one, and cruisectl names it. For that, give each folder `github`: without it, a missing one doesn't count.

For these, all folders count:

| Setting | What counts |
|---|---|
| `agents`, `copilot_review`, `public_story` | only what all of them allow |
| `ask_before_push = true`, `story_key = false` | one is enough |
| `plan_checks = false` | all of them have to say so |
| `most_lines` | the smallest number, and `0` only if no folder has another one |
| `agent` | counts for all. If they name different ones, none is preferred |
| `reviewer` | all that name one have to name the same |
| `review_column` | all that name one have to name the same |
| `rules_after` | all of them have to set it, and the highest number counts |
| `ai_stories = "draft"` | one is enough, for all repos of the Jira project |
| `quick_environments` | add the environment to each folder |

The branches and work folders of all stories belong to the first folder.

## `[loop]`

The limits for [agents that work by themselves](agents.md#limits).

| Setting | What it does | Without it |
|---|---|---|
| `agents` | How many work at the same time, for each profile | `2` |
| `waiting_prs` | No other story begins while so many pull requests of agents wait for the team | `2` |
| `minutes` | For one step of an agent | `60` |
| `turns` | Also for one step | `200` |
| `hours` | For all steps of a story together | `4` |
| `dollars` | For a story, as far as the agent tells its price | `20` |
| `million_tokens` | For the parts of a story without a price | `30` |

## `[ai]`

For the programs that [write and check stories](stories-with-ai.md) and help with pull requests.

| Setting | What it does | Without it |
|---|---|---|
| `programs` | Which ones are asked, the first one first. `[]` turns them off | Claude Code, GitHub Copilot CLI and OpenCode |
| `variables` | Variables that these programs get, such as `["CODEX_API_KEY"]` | none |

## `[notifications]`

[Notifications](notifications.md) says more about each of them.

| Setting | You hear when | Without it |
|---|---|---|
| `needs_me` | an agent needs you | on |
| `finished` | an agent has finished | on |
| `failed` | an agent failed | on |
| `reviews` | somebody wants a review, or your pull request got a yes or a wish for changes | on |
| `comments` | a colleague commented on your pull request | on |
| `pipelines` | a pipeline failed | on |
| `sounds` | `true` plays a sound too. The table `[notifications.sounds]` chooses a file for `needs_me`, `finished` and `failed`, or `false` for none | off |
| `quiet` | Hours without notifications, such as `"22:00-07:00"` | none |

## `[keys]`

Keys of your own, such as `undo = ["U"]`. [Your own keys](keys.md#your-own-keys) says how.
