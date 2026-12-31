# Agents and their models

Claude Code, OpenCode, Codex, Antigravity CLI and GitHub Copilot CLI can work by themselves. If you name a model, as in `"claude: opus"`, all folders of the repo have to allow the same one.

Behind the model you can say how hard it thinks, as in `"codex: gpt-6-sol#medium"`. A higher level often gives better work, but takes longer and costs more. The level counts for every step and in a terminal, and you can name one in `programs` under `[ai]` too. If several folders of the repo name this model, all have to name the same level.

| Agent | Levels |
|---|---|
| `agy` | `none`, `low`, `medium`, `high`, `xhigh`, `max` |
| `claude`, `codex` | `low`, `medium`, `high`, `xhigh`, `max` |
| `copilot` | `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max` |
| `opencode` | the variants that OpenCode has for the model, none for a model of Ollama |

Not every model has all levels. If yours lacks the one in your settings, the agent stops and says so. Only Claude Code goes on without a word, with a lower level or none, so the name can show a level that it didn't use. Some names of `agy`, such as `gemini-4-neon-high`, have the level in them already and take no other one. Without a level, the program chooses one itself, which can be `low`. The level is part of the name in the form before the start, in the pull request and in `:numbers`, so you can compare levels there.

## OpenCode

- You need version 2, from 2.2.6 on.
- Name a model with its service, such as `agents = ["opencode: anthropic/claude-sonnet-5"]`. The service can be `anthropic`, `openai`, `opencode`, `openrouter` or, for a model on this computer, `ollama`.
- Agents have a login of their own, and it has to be an API key. An account, such as the one of ChatGPT, doesn't work. If the key is missing, cruisectl shows the command to add it. A model on this computer needs none.
- OpenCode rarely says when a limit of the service ends. cruisectl then asks you how to go on.
- OpenCode sums up a long conversation by itself. What that costs is only known once the step has ended, so a step can cost more than `dollars` by that much.
- If OpenCode doesn't know the price of a model, `dollars` can't limit it. `minutes`, `turns`, `hours` and `million_tokens` still do, and cruisectl asks you after each step that fails. A model on this computer costs nothing.

## Codex

- You need version 0.180.0 or newer, but below 1.0.
- Agents have a login of their own, and it has to be an API key of OpenAI. An account of ChatGPT doesn't work. If the key is missing, cruisectl shows the command to add it.
- Without a model, as in `agents = ["codex"]`, Codex takes the newest one, which can change with an update and cost more.
- Codex doesn't say what a step costs, so `dollars` can't limit it, and the form before the start says so. `minutes`, `turns`, `hours` and `million_tokens` still do, and cruisectl asks you after each step that fails. A turn is an answer of the model. cruisectl reads them every two seconds from the file of the conversation, so a step can go a little over the limit, and an agent that changes this file can hide some. For a limit that surely holds, set a hard spend limit for the project of the key at OpenAI.
- In steps that only read, such as the check of the story, the plan and the review, Codex can still run commands, also programs of the repo, and send something to OpenAI. It can't change the files of the work.
- If your company forbids Codex a command, the agent hears that, but cruisectl can't name it, because Codex doesn't tell.
- With Codex, cruisectl can't tell when a limit of the service ends, so it asks you how to go on.

## Antigravity CLI

- You need version 1.6.6 or newer, but below 2.0. In your settings, it is called `agy`, like its command.
- Agents have a login of their own, and it has to be an [API key of Google](https://aistudio.google.com/apikey). An account of Google doesn't work. If the key is missing, cruisectl shows the command to add it. An agent could read this key, so use one that is for nothing else, and limit it to the Gemini API.
- `agy models` lists the names of the models. Without one, as in `agents = ["agy"]`, Antigravity CLI takes its own choice, which can change with an update and cost more.
- Antigravity CLI doesn't say what a step costs, so `dollars` can't limit it, and the form before the start says so. `minutes`, `turns`, `hours` and `million_tokens` still do, and cruisectl asks you after each step that fails. While a command of the agent runs in the background, cruisectl reads the answers of the model every two seconds from the file of the conversation, so a step can go a little over the limit, and an agent that changes this file can hide some. If cruisectl itself is ended in the middle of a step, the tokens of that step don't count.
- In steps that only read, such as the check of the story, the plan and the review, it can still run commands, also programs of the repo, and send something to Google. It can't change the files of the work.
- It starts in an empty folder and gets no settings, hooks, plugins, skills or MCP servers, neither yours nor those of the repo. A `GEMINI.md` that an agent has changed doesn't count: each step gets the one of the main branch.
- An agent sees only the one file of the program. Homebrew puts a script around it, so name the folder with the real one in `tools`.
- cruisectl can't tell when a limit of the service ends, so it asks you how to go on.

## GitHub Copilot CLI

- You need version 1.0.129 or newer, but below 2.0, and a plan with Copilot. It only works by itself, not in a terminal of cruisectl.
- Agents have a login of their own, and it has to be a [fine-grained token of GitHub](https://github.com/settings/personal-access-tokens/new?name=cruisectl+agents&user_copilot_requests=read) of your own account. Give it the account permission "Copilot Requests", no other permission and no access to private repos. An agent could read this token and use it for all that it may do, and cruisectl can't see what that is. The login of `gh` and classic tokens don't work. If the token is missing, cruisectl shows the command to add it.
- Without a model, as in `agents = ["copilot"]`, Copilot picks one. `agents = ["copilot: <model>"]` avoids that.
- Copilot counts in AI credits of one cent each, and `dollars` counts these, also those that your plan includes. Copilot itself takes no limit below 30 credits for a conversation, so a step can cost up to $0.30 even if less is left. If your plan has no AI credits, `dollars` can't limit it. What it may cost beyond your plan is up to the budget in your billing settings at GitHub.
- Copilot tells the cost only at the end of a step. If a step is cut off, cruisectl counts it from the file of the conversation, which an agent could change, so the cost says "at least".
- A turn is an answer of the model. cruisectl ends Copilot when it wants to go beyond `turns`.
- In steps that only read, it can list, search and read files, but not run commands.
- It gets no settings, hooks, instructions, skills or MCP servers, neither yours nor those of the repo. The guides of the main branch reach it through cruisectl.
- cruisectl can't see what your organization has set for Copilot at GitHub. Copilot asks for that itself.
- cruisectl can't tell when a limit of the service ends, so it asks you how to go on.

## A model on your computer

With `agents = ["opencode: ollama/<model>"]`, the agent works with a model of Ollama on your computer:

- You need Ollama 0.18 or newer, at its usual port 11434, and a model that can use tools. Some models need a newer Ollama.
- An agent needs a model that keeps about 64,000 tokens in mind. Ollama often gives a model far fewer, and then it forgets its task without a word. The model itself has a limit too: its page on [ollama.com](https://ollama.com/library) names it as "Context". So choose a model that can keep enough, and [let Ollama give it 64,000](#choose-a-model-for-your-computer). If the model sets `num_ctx` itself, raise it there. The form before the start warns you if a model keeps too little in mind, or if Ollama can't say how much. Before version 0.40.20, Ollama only says it for a model that sets `num_ctx`. For others the warning stays, although you have set `OLLAMA_CONTEXT_LENGTH`.
- Agents with a small model, below 20 billion parameters, often need your help. The form says so if nothing else is wrong with the model.
- Ollama also has models that run on the internet. Before each start, cruisectl asks Ollama where the model runs, and refuses one that runs elsewhere. It has to rely on what Ollama says.
- The agent can only ask this one model, and nothing else of Ollama. It gets no pictures.
- If your computer is slow, one answer can take long. An agent with a service counts as stalled after 10 minutes in which nothing moves, one with a model on your computer after 45.
- `cruisectl models` says what to look for in a model. See [Choose a model for your computer](#choose-a-model-for-your-computer).

## Choose a model for your computer

cruisectl doesn't recommend a model, since new ones appear all the time. This says in short what to look for and what to do:

```
cruisectl models
```

- **Place:** it has to run on your computer. Ollama marks models that run on the internet as "cloud", and cruisectl refuses them.
- **Tools:** without them, a model can only talk, and no agent starts with it. Ollama [lists the models that can use tools](https://ollama.com/search?c=tools), and `ollama show <model>` names "tools" under "Capabilities".
- **Context:** an agent needs about 64,000 tokens. The page of a model on ollama.com names the most that it can keep in mind, and so does `ollama show` as "context length". Ollama often gives it far fewer, so set that as described below.
- **Size:** with fewer than 20 billion parameters, a model often needs your help, even in a small story. `ollama show` names them as "parameters", and a tag such as `20b` means 20 billion. Some pages also name a smaller number of "active" parameters. All of them count here, not only the active ones.
- **Memory:** a model needs far more than its download, because an agent has to keep a lot in mind. Plan for some GB more on the graphics card, and about 10 GB of the computer's memory beside that.
- **Speed:** what doesn't fit on the graphics card runs in the computer's memory, which is much slower. `ollama ps` shows under "PROCESSOR" how much is on the card. `ollama run <model> --verbose` shows the tokens a second in its last line, "eval rate". The "prompt eval rate" above it is only about reading. With an "eval rate" below 10, a small story can take hours.

[llmfit](https://github.com/AlexsJones/llmfit) estimates how a model runs on your computer, before you download it:

```
llmfit search <model>
llmfit --max-context 64000 info "<maker>/<model>"
```

Search for the name without the part behind the colon, such as `:20b`, or llmfit finds nothing. It lists many changed copies too, so take the full name of the one from its maker, with the right size, for the second command. The result is a first idea, since its speeds can be far too high.

To let agents use the model:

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
