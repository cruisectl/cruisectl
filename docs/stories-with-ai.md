# Stories with an AI

An AI can write a story, improve one, or check whether it is ready.

## Stories by an AI

`:ai pay by invoice` writes the whole story from your note, in your template and in the language of the note, and creates it in the backlog. What the note leaves open stands at the end, as questions. The writing is done by an AI program that you have installed: Claude Code, GitHub Copilot CLI, OpenCode or Codex. It gets no tool that could read your files, change something or run a program, and never talks to Jira. Your note is a draft in the backlog before anything else happens. Before the first text goes to a program, cruisectl asks you, and names the address if your settings of the program have another one. It asks again whenever your note or the template seems to show a password, a token or a key. If you say no, the draft stays.

You can go on working meanwhile; the card says "AI is writing", and `Enter` on it lets you stop the AI at any time. Right after a story was created, `u` deletes it again if nobody has changed it. The story stays a draft and says why if:

- a required field is missing, or the answer doesn't fit the template, such as with a sentence that nobody can read
- a story with the same words in its title exists, you used the same note in the last 24 hours, or a draft or a story on its way came from it
- a list of the board couldn't be read in full, so cruisectl can't know whether the story exists

If another story is only close to the new one, the message names it. If you try the same note again, the new draft takes the place of the old one, unless you have changed that.

To look at every story before it is created, set `ai_stories = "draft"` for a repo. `:ai!` does the other one of the two once.

```toml
[ai]
programs = ["claude", "opencode: ollama/<model>"] # the first one is asked

[[repos]]
path = "~/work/web"
jira_projects = ["PAY"]
ai_stories = "draft"
```

Without a note, `:ai` looks for stories that are missing: in the epic of the story under the cursor, or in the whole backlog. It shows up to five suggestions and marks those that are like a story you have. `v` picks several, `a` answers a question of the AI, `x` never shows a suggestion again (`u` brings it back), `:ai` once more stops the search, and `Enter` writes and creates the picked ones. For this, the AI gets the titles of the stories on your board, the text of the epic and that of two stories.

If a repo names `agents`, no other program gets its stories. If it names a model there, such as `"claude: opus"`, name the same one in `programs`. Without `agents`, or with an empty list, every program under `[ai]` may write stories, after you agreed. It never sees your code. `programs = []` turns this off. Of OpenCode 1, you need version 1.17.0 or newer, and of OpenCode 2, version 2.2.6 or newer. If you leave out `programs`, Claude Code, GitHub Copilot CLI and OpenCode are asked, but not Codex: that one you have to name, as `"codex"`. It needs version 0.180.0 or newer, but below 1.0, and uses the login that you have for it. If you have a key in `CODEX_API_KEY` instead, add `variables = ["CODEX_API_KEY"]` under `[ai]`.

Ollama also has models that run on the internet. If OpenCode uses a model of Ollama, cruisectl asks Ollama where that runs, before it asks you and again before each text. The question then names the place, or says that nobody knows it. If all `agents` of a repo are models of Ollama, such as `agents = ["opencode: ollama/*"]`, its stories only go to a model on this computer. A model whose tag is `cloud` or ends in `-cloud` in that list lifts this limit. cruisectl has to rely on what Ollama says.

An answer of a service may take 3 minutes. A model that runs on this computer gets 30, because it can be slow without a graphics card. You don't have to wait for it: `Enter` on the draft in the backlog offers to stop the writing, and `:ready stop` ends the checks of several stories. Everything else stops when you type the same command once more.

### Improve a story

`:improve say what happens after a refund` lets the AI rewrite the title and the description of the story under the cursor, or of the one that is open. Without a note, it brings the story into your template and makes it clearer. A right click on the story has the same, and `:improve` once more stops it. The AI gets the title and the description, your note and your template. It doesn't see your code or the comments. cruisectl asks you before the first story goes there. It asks again whenever a text seems to show a password, a token or a key.

You then see which lines would change. Nothing goes to Jira before you choose `Save` there. With `Not now`, the change is kept: edit the story to go on with it, or throw it away there. If somebody changed the same in Jira meanwhile, cruisectl asks which version counts. After saving, `u` takes the change back.

The AI can't add pictures, links with other words than their address, or people to call with an `@`. Those that the story has stay if the AI keeps them. If it leaves out a picture or something else that an editor for text can't show, cruisectl names it and asks once more.

An AI can't improve a story if you can't edit its description, or if that has more than 20,000 characters. If the story has a change of yours that Jira doesn't have yet, save it or throw it away first.

## Is a story ready?

`:ready` checks the story under the cursor, or the one that is open: is it clear, can its criteria be tested, and is it small enough for one pull request? A right click on the story has the same. What cruisectl can tell by itself, such as missing criteria, costs nothing. Otherwise it asks the first AI program that may write your stories. That program gets the text of the story, its criteria and comments, the names of its files, and the titles of its subtasks and linked stories. It doesn't see your code. cruisectl asks you before the first story goes there. `:ready` once more stops the check.

The backlog then shows for each story that nobody has started whether it is ready, unclear or too big, and My work does the same for yours. On the board, only your own stories that are unclear stand out. The Story tab tells who said so, why, and which questions are open. As long as nothing about the story changes, checking it again costs nothing. `:log` lists each check with the program that was asked and what it found.

If anything happened to the story in Jira after the check, also a comment or a move, the backlog and My work say "check again" instead. Open the story: if everything that was checked is still the same, the mark counts again without a new check.

`:ready yes` says that the story is ready, whatever an AI thinks. That counts until its title, description or criteria change. If Jira has a newer version of the story than the one on your screen, cruisectl shows you its title and asks first. `:ready no` takes your word back, and then the last answer of an AI counts again.

`:ready ask` opens a comment with the open questions. Change them as you like. When you send it, cruisectl first shows the whole text, and nothing goes to Jira before you choose `Send` there. If you send the questions just as they are, the story stays unclear until somebody answers or changes it. Any other text of yours could already be an answer, so the mark then says "check again".

With stories selected by `v`, `:ready` checks all of them. `:ready sprint` checks the sprint of the story under the cursor, or else the active one. Both leave out stories that somebody has started, also if that happens during the checks, and `:ready sprint` also leaves out sub-tasks. cruisectl first reads the stories, which costs nothing, and then asks you: the question says how many checks an AI has to do, and how long one takes at most. If an answer can't be used, the AI is asked once more. How much each one costs, and how much of your usage is left, only the AI program knows. Stories with an answer that still holds aren't in that number. At most 50 stories can be checked at once.

The checks run one after the other, and the last line shows how far they are. `:ready stop` ends them all, also from another window, and what is checked stays. If the AI program fails, for example at the end of your usage, the rest isn't tried. The same goes if it gives no useful answer twice in a row, or if an answer can't be saved. Type the same command again later: only the rest is checked then.

cruisectl never checks a story by itself for these marks, and it checks one at a time.
