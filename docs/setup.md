# Setup

[Install](../README.md#install) cruisectl first. On macOS, the settings and the data are [in another place](macos.md#files).

## Connect Jira

You need a site in Jira Cloud, whose address ends with `.atlassian.net`, and an [API token](https://id.atlassian.com/manage-profile/security/api-tokens). Then run:

```
cruisectl setup
```

It shows its steps and asks one question at a time. The first one is where your stories are: in Jira, or in [issues on GitHub](#issues-on-github-instead-of-jira). For Jira, it asks for your site, which can be any address that your browser shows in Jira, your email, the token and your project, tests them and finds your board. The token goes into the keyring of your system, never into a file. The rest goes into your settings, `~/.config/cruisectl/default.toml`:

```toml
[jira]
site = "example.atlassian.net"
email = "alex@example.com"
board = 42
```

The next steps are:

- **Repos:** it looks for repos that are on GitHub, in the folder where you started it and in `work`, `src`, `code`, `projects`, `dev`, `git` and `repos` in your home folder. It adds those that you tick, and asks for each which Jira projects belong to it. For others, name their folder.
- **GitHub:** you choose the login of gh or a token of your own, see [below](#connect-github).
- **Agents:** for each agent that is installed, you tick the repos that it may work on. Only repos that have no agent yet are listed. OpenCode needs a model, so you allow it [in the settings](agent-programs.md#opencode). No agent may see any code before you allow it.
- **Your work:** you can open cruisectl at once, also after a setup that only added something.

`Enter` goes on, `Esc` skips a step, and `Ctrl+c` stops. Everything can be clicked too. What you type for the token shows only as dots. What you couldn't see before the end is written to your terminal afterwards.

If the window is smaller than 40 columns and 12 rows, or your terminal calls itself `dumb`, the setup asks with lines of text. To get those anywhere, run `TERM=dumb cruisectl setup`. They ask for less: you name the folder of your repos, GitHub is used as your settings say, and you allow agents in the settings.

In cruisectl, also in the demo, `:connect` closes it and opens the setup. Agents and shells go on meanwhile.

Each step is saved as soon as it works. If you stop, the next `cruisectl setup` goes on from there. You can also run it again to add more repos. If cruisectl is open then, start it again to open shells in them. After the first setup, the line at the bottom says what you can do next, as soon as your stories are there.

The first start asks what you want to do first: see a demo with made-up stories, connect Jira, show issues of GitHub, or neither. The demo needs no account, and the next start asks again. If you choose "Neither, and don't ask again", only `cruisectl setup` asks you. If you have settings already, `cruisectl setup` only adds what is missing. To use a new token later, run `cruisectl login jira`; `cruisectl logout jira` removes it, and the saved board with it. A token belongs to the site and email it was saved for: if you change them in the settings, log in again.

A password manager can hand over the token:

```
password-manager show jira | cruisectl login jira --token-stdin
```

Without a keyring, put the token into the variable `CRUISECTL_JIRA_TOKEN`. The keyring goes first if it has a token for this account too. An engine that runs already only knows the variable if it was started with it; `cruisectl stop` ends it.

A normal token works without choosing any scopes. If you want a limited one, these are the scopes that [Atlassian's documentation](https://developer.atlassian.com/cloud/jira/software/scopes-for-oauth-2-3LO-and-forge-apps/) names for what cruisectl does. If Jira refuses something with such a token, use a normal one.

To read:

- `read:jira-user` and `read:jira-work`
- `read:board-scope:jira-software`, `read:board-scope.admin:jira-software`, `read:sprint:jira-software` and `read:issue:jira-software`
- `read:project:jira`, `read:issue-details:jira` and `read:jql:jira`

To change something. Without these, cruisectl can only show what is in Jira:

- `write:jira-work` for stories, links between them, comments and logged time
- `write:issue:jira-software` for the order of stories and their estimates
- `write:sprint:jira-software` and `write:board-scope:jira-software` for sprints and the backlog

cruisectl reads the board, its sprints and its stories, your name, and what you may do in the project. It changes stories, comments, logged time and sprints when you tell it to. It sends your token only to your site and to `api.atlassian.com`. What it stores and sends is in [Data and access](data-and-access.md).

## Connect GitHub

On the whole screen, `cruisectl setup` asks how to log in to GitHub, and writes the answer into your settings as `login`: `"gh"` as soon as you choose it, `"own"` once your token works. If you skip the question, `login` stays as it is. Before the setup adds your first repo on GitHub, or saves whose issues you want to see, it writes `"own"` if there is no `login` yet, so that cruisectl doesn't use gh before you say so. If you have saved a token of your own already, it takes that one and doesn't ask.

If you use [gh](https://cli.github.com), the program of GitHub, and are logged in there, you need no token. Otherwise make a [classic token](https://github.com/settings/tokens) with the scopes `repo` and `read:org`, and also `project` if your stories are in a [Project](#issues-on-github-instead-of-jira). Then run:

```
cruisectl login github
```

The setup can also ask for it. Both test the token and put it into the keyring of your system. `--token-stdin` takes it from a password manager, as for Jira, and without a keyring there is the variable `CRUISECTL_GITHUB_TOKEN`.

cruisectl looks at the repos in your settings that are on GitHub. `cruisectl setup` says as whom you are connected and which of them it can't read. Nothing else has to be set, but this can be:

```toml
[github]
user = "alex" # refuse every other login
login = "own" # only your token, or "gh" for only the login of gh
ai_reviewers = ["review-helper"] # accounts that are an AI, beside all bots, and bots that you trust

[[repos]]
path = "~/work/pay"
github = "shop/pay" # if the remote of the folder is another repo
quick_environments = ["staging"] # approve deployments to these with a yes
```

To approve a deployment, you type the name of its environment. For those in `quick_environments`, a yes is enough. Write each name exactly as GitHub shows it: any other one still has to be typed. A change of this list counts at once. If two folders have the same repo, add the environment to both, and give both `github`: without it, a folder that is missing doesn't count.

Without `login`, the login of gh comes first, and your token counts only if gh isn't installed or nobody is logged in there. For GitHub Enterprise Cloud with an address of its own, add `host = "example.ghe.com"`. A saved token belongs to the host it was saved for, and cruisectl sends it only to the API of that host.

Without `read:org`, cruisectl can't name a team that has to review. If you add a scope to a token later, type `:sync` once. A fine-grained token works too, but GitHub may not let it read checks. Then cruisectl says that it can't tell whether a pull request is clean. For the pipeline runs it needs the permission "Actions: read", and to start, rerun or cancel them "Actions: write". To approve or reject deployments, it needs "Deployments: write".

`cruisectl logout github` removes the token, and the saved pull requests and issues with it. A login of gh ends only with `gh auth logout`.

### A login for Git

To fetch and push, cruisectl uses the login that Git itself has, never your token. If `git push` works in a repo without asking for a password, there is nothing to do. If not, and the address of the repo begins with `https://`, let Git use the login of gh:

```
gh auth login
gh auth setup-git
```

For an address that begins with `git@`, you need an [SSH key](https://docs.github.com/authentication/connecting-to-github-with-ssh).

## Issues on GitHub instead of Jira

The stories can also come from issues on GitHub. Run `cruisectl setup` and choose "In issues on GitHub". It asks nothing about Jira. After your repos and [the login for GitHub](#connect-github), it asks for two things:

- **The repos with your issues.** Those that you have just added are ticked if their issues can be read. You can name others, like `shop/pay` or by their address.
- **Your Project**, if you use one: its address, or its owner and number, like `shop/7`.

It checks each name on GitHub. If one can't be read, it says why, and you can correct it, or enter it again to take it as it is. Both are saved in your settings, where you can change them later:

```toml
[issues]
repos = ["shop/pay", "shop/web"]
project = "shop/7" # if you use a Project: its owner and number, as in its address
```

Every later `cruisectl setup` says which of them it can't read. A profile shows one board: if your settings have `[jira]`, remove that table first, or use another profile with `--profile`.

- **With a Project**, the board has its columns, sprints, estimates and order, and shows only the issues in it, also those of other repos. An issue of `repos` that isn't in the Project isn't shown. The columns come from its field "Status", the sprints from the field "Sprint" or "Iteration", and the estimates from "Estimate", "Story points" or "Points". Your login needs a right to read Projects, and to move or plan issues also one to change them: for that of gh, run `gh auth refresh -s project`. For a Project of an organization, a fine-grained token needs "Projects: write". It can't have a right for the Project of a person. If your login can't read the Project, you see the issues of `repos`.
- **Without a Project**, there are no sprints and no estimates, and the newest issue comes first. You can't change that order.

To create issues, edit them, comment on them and move them, a fine-grained token needs "Issues: write".

To see the pull requests of your issues too, add their repos under `[[repos]]`, as in [Connect GitHub](#connect-github). The list `agents` there also says which AI may get the issues of this repo. For issues of a repo that isn't there, the lists of all your other repos count, and without any there is no limit. More is in [Only models on your computer](data-and-access.md#only-models-on-your-computer).

Closed issues stay on the board for two weeks. cruisectl reads at most 500 open issues of a repo, or the first 1,000 items of a Project, and says so if there are more.

What you can do with these issues, and what doesn't work, is in [Issues on GitHub](github-issues.md).

## Proxies

Requests to Jira and GitHub use the proxy in `HTTPS_PROXY` or `ALL_PROXY`. For a SOCKS proxy that should also look up names, write `socks5h://` instead of `socks5://`.
