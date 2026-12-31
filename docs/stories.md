# Stories

How to write, plan and move stories, comment on them and log time. An AI can [write or improve them](stories-with-ai.md) too.

## New stories

1. `w` opens a form for a new story.
2. `Enter` on the description opens your editor, with the template of the work type. It is the editor in `$VISUAL` or `$EDITOR`, or else `nvim`, `vim` or `vi`.
3. `Ctrl+s` creates the story.

In every form, `F2` does the same as `Ctrl+s`, which Zellij usually keeps for itself. Many forms also have a last row that sends them: click it, or go there with `Tab` and press `Enter`.

### Drafts

What you type is kept as a draft on your computer until Jira has the story. Drafts stand in the backlog, or in the sprint you chose, marked as "not saved". `Enter` opens them again.

- **Jira's answer gets lost:** cruisectl looks for the story and never creates it a second time unless you say so.
- **The terminal closes while your editor is open:** the next start offers what you saved there. If you start again within 15 seconds and it's missing, start once more.
- **You change a draft in two windows:** both texts stay.

### Templates

Without a template of yours, a new story starts with the default description of its work type in Jira, or else with one of cruisectl. For your own, name a file for each work type. The path is one in the repo, or begins with `~/` or `/`:

```toml
[[repos]]
path = "~/work/web"
jira_projects = ["PAY"] # the stories of these projects get the templates
templates = { story = "docs/story.md", bug = "~/templates/bug.md" }
```

The file is Markdown, and what stands in `<!-- -->` is a hint for you that never gets to Jira. It can begin with a head that fills in the start of the title, the labels and the epic:

```
---
title: "[Web] "
labels: web, frontend
epic: PAY-7
---
```

## Editing a story

`e` opens the same form for a story that Jira has, and `Ctrl+s` saves only what you changed. `u` takes a saved change back, unless somebody changed the same field since.

- **Somebody else changed the story meanwhile:** if it was another field or another paragraph, both changes stay. If it was the same one, you see both versions and decide.
- **A field is locked:** your project's edit screen in Jira doesn't have it, and the form says so. A description is locked if it couldn't come back from your editor as it was; `Enter` on it opens your browser.
- **Your text no longer has a picture or a file:** cruisectl asks before it saves.
- **The change isn't in Jira yet:** it is kept on your computer. The story says "change not saved", and `e` goes on with it.

## Comments and time

| Key | What it does |
|---|---|
| `c` | Writes a comment on the story |
| `C` | Answers the comment under the cursor |
| `E` | Edits the comment under the cursor, if it's yours |
| `T` | Logs time |

Write comments in Markdown, in the form or with `Ctrl+e` in your editor. `@` offers the people whom you can mention. `Ctrl+s` sends.

**Who sees it:** the form says so. An answer to a comment that only some people can see stays among them. If other people can see your comment than the form said, or cruisectl can't find out who can, it warns you. The warning stays in `:unsent` until you have read it.

**Drafts:** what you type is kept until Jira has it, and `:unsent` lists what is left. If Jira's answer gets lost, cruisectl looks for the comment and never sends it a second time unless you say so. If your comment was changed in Jira while you were editing it, cruisectl shows both texts and asks.

### Typing and Vim keys

You can type at once, and `Esc` closes the form in two steps:

1. The first `Esc` ends typing. The last line of the form then says **NAVIGATION** instead of **TYPING**, and letters are keys of Vim. `i`, `Enter` or a click into the text lets you type again.
2. The second `Esc` closes the form and keeps your text.

As long as a new comment is empty, one `Esc` is enough. If you have deleted the whole text, cruisectl asks before it throws the draft away.

These work in **NAVIGATION**, also with a number before them:

| Keys | What they do |
|---|---|
| `h` `j` `k` `l`, arrows, `w` `b` `e`, `0` `^` `$`, `f` `t` `F` `T`, `gg` `G`, `{` `}`, `Ctrl+d` `Ctrl+u` | Move. `j` and `k` go through the rows on the screen |
| `i` `a` `I` `A` `o` `O` | Type |
| `d` `c` `y` with a move or with `iw` or `aw`, `dd` `cc` `yy`, `x` `X` `D` `C` `s` `S` `r` | Delete, change, copy, replace |
| `p` `P`, `u` `Ctrl+r` | Put in what you deleted or copied, undo, redo |
| `ZZ` or `:wq` | Send |
| `:w` | Save the draft. Nobody else sees it |
| `:q`, `:q!` | Close and keep the draft, throw it away |
| `Ctrl+c` | End typing, as the first `Esc` does |

## Columns

`H` and `L` move a card to the column beside it. `m` lists all columns that a card can go to, so it can also go past one, if the workflow in Jira allows it. `m` works in an open story, in My work and in the backlog too.

## Sprints

`B` or `:sprint` lists what you can do with the sprints of your board. `:sprint create`, `:sprint start` and `:sprint close` go there directly. In the backlog, `M` moves the story or all selected ones to a sprint or back.

If two sprints have the same name, their IDs in Jira stand beside them.

### Complete a sprint

1. cruisectl shows what is still open in the sprint, also stories that your board hides.
2. You choose where those of your board go. Stories of other boards go to their own backlogs.
3. You type the name of the sprint, because Jira can't take this back. If another one has the same name, you type its ID too.

The sprint ends only after everything open has left it. If anything goes wrong on the way, it stays open, and cruisectl names the stories that have already left it.

## Kanban boards

A board without sprints shows all of its stories in their columns. If it has a backlog, `:backlog` lists the board and the backlog, and `b` takes a story from one to the other.

- **In a company-managed project,** the backlog is a column of the board, so there the story gets another status.
- **In a team-managed project,** finished stories stay on the board.

A column with a limit shows `3/4`. With `! 5/4` it has too many stories, and with `! 1 (min 2)` too few. That is only a warning, and you can still move every story.
