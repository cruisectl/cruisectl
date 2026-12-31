# Stories with an AI

An AI can write a story, suggest missing ones, improve one, or check whether it is ready.

| Command | What it does |
|---|---|
| `:ai pay by invoice` | [Writes a story](#write-a-story) from your note |
| `:ai` | [Suggests stories](#suggest-missing-stories) that are missing |
| `:improve` | [Rewrites a story](#improve-a-story), and you see the change first |
| `:ready` | [Checks whether a story is ready](#is-a-story-ready) to start |

The AI never sees your code and never talks to Jira itself. Before the first text goes to it, cruisectl asks you. [What an AI gets](data-and-access.md#what-an-ai-gets) lists the rest.

## Write a story

`:ai pay by invoice` writes the whole story from your note, in your [template](stories.md#templates) and in the language of the note, and creates it in the backlog. What the note leaves open stands at the end, as questions.

You can go on working meanwhile. The card says "AI is writing", and `Enter` on it lets you stop the AI. Right after a story was created, `u` deletes it again if nobody has changed it.

If the note or the template seems to show a password, a token or a key, cruisectl asks you before it sends them. If you say no, your note stays as a draft in the backlog.

### When it stays a draft

The story isn't created and says why if:

- a required field is missing, or the answer doesn't fit the template
- a story with the same words in its title exists, you used the same note in the last 24 hours, or a draft or a story on its way came from it
- a list of the board couldn't be read in full, so cruisectl can't know whether the story exists

If another story is only close to the new one, the message names it. If you try the same note again, the new draft takes the place of the old one, unless you have changed that.

### Look at each story first

Set `ai_stories = "draft"` for a repo to look at every story before it is created. `:ai!` does the other one of the two once.

```toml
[[repos]]
path = "~/work/web"
jira_projects = ["PAY"]
ai_stories = "draft"
```

## Suggest missing stories

Without a note, `:ai` looks for stories that are missing: in the epic of the story under the cursor, or in the whole backlog. It shows up to five suggestions and marks those that are like a story you have.

| Key | What it does |
|---|---|
| `v` | Picks several |
| `Enter` | Writes and creates the picked ones |
| `a` | Answers a question of the AI |
| `x` | Never shows a suggestion again. `u` brings it back |

`:ai` once more stops the search.

## Improve a story

`:improve` brings the story under the cursor, or the open one, into your template and makes it clearer. With a note, such as `:improve say what happens after a refund`, it does what you say. `:improve` once more stops it.

You then see which lines would change. Nothing goes to Jira before you choose `Save` there. With `Not now`, the change is kept: edit the story to go on with it, or throw it away there. If somebody changed the same in Jira meanwhile, cruisectl asks which version counts. After saving, `u` takes the change back.

- **What the AI can't add:** pictures, links with other words than their address, or people to call with an `@`. Those that the story has stay if the AI keeps them. If it leaves out a picture or something else that an editor for text can't show, cruisectl names it and asks once more.
- **When it isn't possible:** you can't edit the description, or it has more than 20,000 characters. If the story has a change of yours that Jira doesn't have yet, save it or throw it away first.
- **If a text seems to show a password, a token or a key,** cruisectl asks you before it sends it.

## Is a story ready?

`:ready` checks the story under the cursor, or the open one: is it clear, can its criteria be tested, and is it small enough for one pull request? What cruisectl can tell by itself, such as missing criteria, costs nothing. Otherwise it asks an AI. `:ready` once more stops the check.

The Story tab tells who said so, why, and which questions are open. The backlog shows the answer for each story that nobody has started, and My work for yours. On the board, only your own stories that are unclear stand out. `:log` lists each check. cruisectl never checks a story by itself for these marks.

**If the story changes in Jira,** also with a comment or a move, the mark says "check again". Open the story: if everything that was checked is still the same, the mark counts again without a new check.

### Say it yourself

- `:ready yes` says that the story is ready, whatever an AI thinks. That counts until its title, description or criteria change. If Jira has a newer version than your screen, cruisectl shows you its title and asks first.
- `:ready no` takes your word back, and then the last answer of an AI counts again.

### Ask the open questions

`:ready ask` opens a comment with the open questions. Change them as you like. cruisectl shows the whole text once more, and nothing goes to Jira before you choose `Send` there.

If you send the questions just as they are, the story stays unclear until somebody answers or changes it. Any other text of yours could already be an answer, so the mark then says "check again".

### Check several stories

With stories selected by `v`, `:ready` checks all of them. `:ready sprint` checks the sprint of the story under the cursor, or else the active one. Both leave out stories that somebody has started, and `:ready sprint` also leaves out sub-tasks. At most 50 stories can be checked at once.

cruisectl asks you first, and says how many checks an AI has to do and how long one takes at most. Stories with an answer that still holds aren't in that number. If an answer can't be used, the AI is asked once more. How much each check costs, only the AI program knows.

The checks run one after the other, and the last line shows how far they are. `:ready stop` ends them all, and what is checked stays. The rest isn't tried if the AI program fails, for example at the end of your usage, if it gives no useful answer twice in a row, or if an answer can't be saved. Type the same command again later to check only the rest.

## Which AI is asked

```toml
[ai]
programs = ["claude", "opencode: ollama/<model>"] # the first one is asked
```

- **Without `programs`,** Claude Code, GitHub Copilot CLI and OpenCode are asked. `programs = []` turns this off.
- **OpenCode** needs version 1.17.0 or newer, and of OpenCode 2, version 2.2.6 or newer.
- **Codex** is only asked if you name it, as `"codex"`. It needs version 0.180.0 or newer, but below 1.0, and uses the login that you have for it. If you have a key in `CODEX_API_KEY` instead, add `variables = ["CODEX_API_KEY"]` under `[ai]`.
- **If a repo names `agents`,** no other program gets its stories. If it names a model there, such as `"claude: opus"`, name the same one in `programs`. Without `agents`, or with an empty list, every program under `[ai]` may write stories, after you agreed.

An answer of a service may take 3 minutes. A model that runs on this computer gets 30, because it can be slow without a graphics card.

### Models of Ollama

Some of them run on the internet. cruisectl asks Ollama where a model runs, before it asks you and again before each text. The question then names the place, or says that nobody knows it.

If all `agents` of a repo are models of Ollama, such as `agents = ["opencode: ollama/*"]`, its stories only go to a model on this computer. [Only models on your computer](data-and-access.md#only-models-on-your-computer) says what lifts this limit and what cruisectl can't know.
