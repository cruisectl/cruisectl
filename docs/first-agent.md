# Your first issue with an agent

From the install to a pull request that an agent has built. You need Linux, macOS or [Windows with WSL 2](windows.md), a repo on GitHub, and an issue in Jira. Agents don't work for [issues on GitHub](github-issues.md). [On macOS](macos.md#agents), only Claude Code can be one.

cruisectl calls an issue a story.

## 1. Install

1. [Install cruisectl](install.md). On Linux and WSL 2, also install the package `bubblewrap` in version 0.8 or newer, in which agents run. macOS has a sandbox of its own.
2. Install an agent program, for example [Claude Code](https://claude.com/claude-code). [Agents and their models](agent-programs.md) lists all of them.

To look around first, `cruisectl --demo` shows made-up stories, also some that agents have built.

## 2. Connect

Run this in the folder where your repos are:

```
cruisectl setup
```

It asks for your site, your email and a token of Jira, finds your repos, connects GitHub, and lists your agents. **Tick the repo that your agent may see.** No agent sees any code before that. [Setup](setup.md) explains each step.

## 3. Say how the repo is tested

Your repo has an entry in `~/.config/cruisectl/default.toml` now. Add the last three lines to it, with the commands of your repo:

```toml
[[repos]]
path = "~/work/web"
jira_projects = ["PAY"]
agents = ["claude"]
setup = "npm ci" # installs what the tests need
test = "npm test" # has to pass before anything is committed
package_servers = ["registry.npmjs.org"] # the setup reaches no other server
```

Without `test`, nobody runs your tests before the pull request. If `cargo`, `node` or another program is installed in your home folder, name its folder [in `tools`](agents.md#programs-in-your-home-folder).

Open cruisectl, type `:repos`, and press `r` on the repo. It runs the setup and the tests once, without an agent. If something is missing, the page says what to do.

## 4. Hand over a story

Take a small story whose criteria can be tested.

1. Press `s` on it.
2. At `Works`, choose `by itself`. For a small story, choose `without planned checks`.
3. Read what the form says about the limits for time and money. `dollars` under `[loop]` [changes them](agents.md#limits).
4. Press `Ctrl+s`.

If the agent isn't logged in, cruisectl shows the command for that. Agents have a login of their own.

## 5. Follow it

`:queue` lists the stories that agents build. `Enter` opens one on its Agent tab, with each step, its time and its price. You can close cruisectl meanwhile: the work goes on.

If the agent needs you, the question stands there with your answers below it. If the story isn't clear enough, that comes first.

## 6. Look at the result

When the work is done, you find a draft pull request that was tested and reviewed by a second agent. On the story:

- The **Overview** tab shows for each criterion what proves it.
- The **Changes** tab shows the code. `c` writes a note on a line.
- `C` tells the agent what to change, with your notes.
- `p` sends the pull request to your team.

Read the change before you send it. A proof only says that a test passed, not that it tests the right thing.

## What next

- [Agents that work by themselves](agents.md): each step, and the limits
- [Follow the agents](follow-agents.md): all keys, and how to take the work over
- [Data and access](data-and-access.md): what agents can reach, and what is sent
