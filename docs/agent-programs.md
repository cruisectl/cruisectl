# Agents and their models

What each program needs, how to choose its model, and what cruisectl can't know about it.

| Program | In `agents` | Version | Login for agents |
|---|---|---|---|
| Claude Code | `claude` | | your account |
| [OpenCode](#opencode) | `opencode: <service>/<model>` | 2.2.6 or newer, below 3.0 | an API key |
| [Codex](#codex) | `codex` | 0.180.0 or newer, below 1.0 | an API key of OpenAI |
| [Antigravity CLI](#antigravity-cli) | `agy` | 1.6.6 or newer, below 2.0 | an API key of Google |
| [GitHub Copilot CLI](#github-copilot-cli) | `copilot` | 1.0.129 or newer, below 2.0 | a token of GitHub |

All of them can [work by themselves](agents.md), and all but GitHub Copilot CLI also [in a terminal](agent-in-a-terminal.md). Agents have a login of their own. If it is missing, cruisectl shows the command to add it. A [model on your computer](#a-model-on-your-computer) needs none.

## Choose the model

Name it behind the program, as in `agents = ["claude: opus"]`. All folders of the repo have to allow the same one. Without a model, Codex, Antigravity CLI and GitHub Copilot CLI choose one themselves. That can change with an update and cost more. OpenCode always needs one.

### How hard it thinks

Put the level behind the model, as in `"codex: gpt-6-sol#medium"`. A higher level often gives better work, but takes longer and costs more. It counts for every step and in a terminal, and you can name one in `programs` under `[ai]` too. If several folders of the repo name this model, all have to name the same level.

| Agent | Levels |
|---|---|
| `agy` | `none`, `low`, `medium`, `high`, `xhigh`, `max` |
| `claude`, `codex` | `low`, `medium`, `high`, `xhigh`, `max` |
| `copilot` | `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max` |
| `opencode` | the variants that OpenCode has for the model, none for a model of Ollama |

- **Not every model has all levels.** If yours lacks the one in your settings, the agent stops and says so. Only Claude Code goes on without a word, with a lower level or none, so the name can show a level that it didn't use.
- **Some names of `agy`,** such as `gemini-4-neon-high`, have the level in them already and take no other one.
- **Without a level,** the program chooses one itself, which can be `low`.

The level is part of the name in the form before the start, in the pull request and in `:numbers`, so you can compare levels there.

## If a program isn't found

An agent finds these programs if they were installed in the usual way:

- Codex with OpenAI's own installer or with npm
- Antigravity CLI with Google's installer
- GitHub Copilot CLI with GitHub's installer or with npm

If one of them or Node.js is in another place in your home folder, such as `~/.nvm/versions/node/v22.12.0`, name that folder [in `tools`](agents.md#the-tests).

## Limits that don't work with every program

[The limits for a story](agents.md#limits) need the program to say what a step costs and when a limit of the service ends. Not all do:

- **`dollars` can't limit Codex and Antigravity CLI,** and the form before the start says so. The same goes for a model of OpenCode whose price it doesn't know, and for Copilot if your plan has no AI credits. `minutes`, `turns`, `hours` and `million_tokens` still count, and cruisectl asks you after each step that fails.
- **When a limit of the service ends,** OpenCode rarely says, and Codex, Antigravity CLI and GitHub Copilot CLI never do. cruisectl then asks you how to go on.
- **Codex and Antigravity CLI can go a little over a limit.** A turn is an answer of the model. cruisectl reads them every two seconds from the file of the conversation, and an agent that changes this file can hide some.

## OpenCode

- **Model:** name it with its service, such as `agents = ["opencode: anthropic/claude-sonnet-5"]`. The service can be `anthropic`, `openai`, `opencode`, `openrouter` or, for a model on this computer, `ollama`.
- **Login:** an account, such as the one of ChatGPT, doesn't work.
- **Cost:** OpenCode sums up a long conversation by itself. What that costs is only known once the step has ended, so a step can cost more than `dollars` by that much. A model on this computer costs nothing.

## Codex

- **Login:** an account of ChatGPT doesn't work.
- **Cost:** for a limit that surely holds, set a hard spend limit for the project of the key at OpenAI.
- **Steps that only read,** such as the check of the story, the plan and the review: Codex can still run commands, also programs of the repo, and send something to OpenAI. It can't change the files of the work.
- **If your company forbids Codex a command,** the agent hears that, but cruisectl can't name it, because Codex doesn't tell.

## Antigravity CLI

- **Model:** `agy models` lists the names.
- **Login:** an [API key of Google](https://aistudio.google.com/apikey). An account of Google doesn't work. An agent could read this key, so use one that is for nothing else, and limit it to the Gemini API.
- **Cost:** if cruisectl itself is ended in the middle of a step, the tokens of that step don't count.
- **Steps that only read:** it can still run commands, also programs of the repo, and send something to Google. It can't change the files of the work.
- **Settings:** it starts in an empty folder and gets no settings, hooks, plugins, skills or MCP servers, neither yours nor those of the repo. A `GEMINI.md` that an agent has changed doesn't count: each step gets the one of the main branch.
- **With Homebrew:** an agent sees only the one file of the program, and Homebrew puts a script around it. Name the folder with the real one in `tools`.

## GitHub Copilot CLI

- **Login:** you need a plan with Copilot and a [fine-grained token of GitHub](https://github.com/settings/personal-access-tokens/new?name=cruisectl+agents&user_copilot_requests=read) of your own account. The login of `gh` and classic tokens don't work.
- **Give the token the account permission "Copilot Requests",** no other permission and no access to private repos. An agent could read it and use it for all that it may do, and cruisectl can't see what that is.
- **Steps that only read:** it can list, search and read files, but not run commands.
- **Settings:** it gets no settings, hooks, instructions, skills or MCP servers, neither yours nor those of the repo. The guides of the main branch reach it through cruisectl. cruisectl can't see what your organization has set for Copilot at GitHub. Copilot asks for that itself.

### What Copilot costs

Copilot counts in AI credits of one cent each, and `dollars` counts these, also those that your plan includes. What it may cost beyond your plan is up to the budget in your billing settings at GitHub.

- Copilot itself takes no limit below 30 credits for a conversation, so a step can cost up to $0.30 even if less is left.
- It tells the cost only at the end of a step. If a step is cut off, cruisectl counts it from the file of the conversation, which an agent could change, so the cost says "at least".
- cruisectl ends Copilot when it wants to go beyond `turns`.

## A model on your computer

With `agents = ["opencode: ollama/<model>"]`, the agent works with a model of [Ollama](https://ollama.com) on your computer. You need Ollama 0.18 or newer, at its usual port 11434, and a model that can use tools. Some models need a newer Ollama.

- **Context:** an agent needs a model that keeps about 64,000 tokens in mind. Ollama often gives a model far fewer, and then it forgets its task without a word. [Let Ollama give it 64,000](#set-up-ollama). If the model sets `num_ctx` itself, raise it there.
- **The warning in the form** comes if a model keeps too little in mind, or if Ollama can't say how much. Before version 0.40.20, Ollama only says it for a model that sets `num_ctx`. For others the warning stays, although you have set `OLLAMA_CONTEXT_LENGTH`.
- **Small models,** below 20 billion parameters, often need your help. The form says so if nothing else is wrong with the model.
- **Models on the internet:** Ollama has them too. Before each start, cruisectl asks Ollama where the model runs, and refuses one that runs elsewhere. It has to rely on what Ollama says.
- **What the agent can reach:** only this one model, and nothing else of Ollama. It gets no pictures.
- **On a slow computer,** one answer can take long. An agent with a service counts as stalled after 10 minutes in which nothing moves, one with a model on your computer after 45.

## Choose a model for your computer

cruisectl doesn't recommend a model, since new ones appear all the time. This says in short what to look for and what to do:

```
cruisectl models
```

- **Place:** it has to run on your computer. Ollama marks models that run on the internet as "cloud", and cruisectl refuses them.
- **Tools:** without them, a model can only talk, and no agent starts with it. Ollama [lists the models that can use tools](https://ollama.com/search?c=tools), and `ollama show <model>` names "tools" under "Capabilities".
- **Context:** an agent needs about 64,000 tokens. The page of a model on ollama.com names the most that it can keep in mind, and so does `ollama show` as "context length". Ollama often gives it far fewer, so [set that](#set-up-ollama).
- **Size:** with fewer than 20 billion parameters, a model often needs your help, even in a small story. `ollama show` names them as "parameters", and a tag such as `20b` means 20 billion. Some pages also name a smaller number of "active" parameters. All of them count here, not only the active ones.
- **Memory:** a model needs far more than its download, because an agent has to keep a lot in mind. Plan for some GB more on the graphics card, and about 10 GB of the computer's memory beside that.
- **Speed:** what doesn't fit on the graphics card runs in the computer's memory, which is much slower. `ollama ps` shows under "PROCESSOR" how much is on the card. `ollama run <model> --verbose` shows the tokens a second in its last line, "eval rate". The "prompt eval rate" above it is only about reading. With an "eval rate" below 10, a small story can take hours.

### Try it before you download it

[llmfit](https://github.com/AlexsJones/llmfit) estimates how a model runs on your computer:

```
llmfit search <model>
llmfit --max-context 64000 info "<maker>/<model>"
```

Search for the name without the part behind the colon, such as `:20b`, or llmfit finds nothing. It lists many changed copies too, so take the full name of the one from its maker, with the right size, for the second command. The result is a first idea, since its speeds can be far too high.

### Set up Ollama

1. Install the newest [Ollama](https://ollama.com), since new models need it, and OpenCode 2.
2. Let Ollama give its models 64,000 tokens. In its app, there is a slider in the settings. If it runs as a service, as after the usual installation on Linux, run `sudo systemctl edit ollama`, add these lines, and then run `sudo systemctl restart ollama`:

   ```ini
   [Service]
   Environment="OLLAMA_CONTEXT_LENGTH=64000"
   ```

   While a model runs, `ollama ps` shows under "CONTEXT" how many it really has.
3. Download the model with `ollama pull <model>`.
4. Name it in the `agents` of the repo in your settings: `"opencode: ollama/<model>"`. If the repo has `agents` already, add it to that list. Only one model of OpenCode can be there, by its full name, so replace an older one. With two, no agent with OpenCode starts.

If the repo also allows another agent and names no `reviewer`, OpenCode with this model reviews the work of the other one. To avoid that, name the other one, for example with `reviewer = "claude"`.
