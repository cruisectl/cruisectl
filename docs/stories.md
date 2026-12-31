# Stories

How to write, plan and move stories, comment on them and log time.

## New stories

`w` opens a form for a new story. The description starts with the template of its work type, and `Enter` on it opens your editor: the one in `$VISUAL` or `$EDITOR`, or else `nvim`, `vim` or `vi`. `Ctrl+s` creates the story. In every form, `F2` does the same as `Ctrl+s`, which Zellij usually keeps for itself. The forms for pull requests, for answers to an agent, for reasons, for notes to an agent in a terminal and for starting an agent also have a last row that sends them: click it, or go there with `Tab` and press `Enter`.

For templates of your own, name a file for each work type. The path is one in the repo, or begins with `~/` or `/`:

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

Without a file, a new story starts with the default description of its work type in Jira, or else with a template of cruisectl.

What you type is kept as a draft on your computer until Jira has the story. Drafts stand in the backlog, or in the sprint you chose, marked as "not saved"; `Enter` opens them again. If Jira's answer gets lost, cruisectl looks for the story and never creates it a second time unless you say so. If a terminal closes while your editor is open, the next start offers what you saved there. If you start again within 15 seconds and it's missing, start once more. If you change a draft in two windows, both texts stay.

## Editing a story

`e` opens the same form for a story that Jira has: under the cursor on the board and in the lists, or the one that is open. `Ctrl+s` saves only what you changed. What your project's edit screen in Jira doesn't have is locked, and the form says why.

Before it saves, cruisectl looks at what Jira has now. If somebody else changed another field or another paragraph, both changes stay. If it's the same one, you see both versions and decide. A description that can't come back from your editor as it was is locked; `Enter` on it opens your browser. If your text no longer has a picture or a file, cruisectl asks before it saves.

A change that isn't in Jira yet is kept on your computer. The story says "change not saved", and `e` goes on with it. `u` takes a saved change back, unless somebody changed the same field since.

## Comments and time

`c` writes a comment on the story that is open or selected, and `T` logs time on it. In the text of a story, `C` answers the comment under the cursor and `E` edits it if it's yours. Comments are written in Markdown, in the form or with `Ctrl+e` in your editor. `@` offers the people whom you can mention. `Ctrl+s` sends.

You can type at once, and `Esc` closes the form in two steps. The first one ends typing, and the last line of the form then says **NAVIGATION** instead of **TYPING**: letters are keys of Vim now. `i`, `Enter` or a click into the text lets you type again. The second `Esc` closes the form and keeps your text. As long as a new comment is empty, one `Esc` is enough. If you have deleted the whole text, cruisectl asks before it throws the draft away.

If you know Vim, these work in **NAVIGATION**, also with a number before them:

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

The form says who will see the comment. An answer to a comment that only some people can see stays among them.

What you type is kept as a draft until Jira has it, and `:unsent` lists what is left. If Jira's answer gets lost, cruisectl looks for the comment and never sends it a second time unless you say so. If your comment was changed in Jira while you were editing it, cruisectl shows both texts and asks.

If other people can see your comment than the form said, or cruisectl can't find out who can, it warns you. The warning stays in `:unsent` until you have read it.

## Columns

`H` and `L` move a card to the column beside it. `m` lists the other columns that a card can go to. So it can also go past one, such as when the workflow in Jira leads from To Do straight to Done. `m` works in an open story, in My work and in the backlog too.

## Sprints

`B` or `:sprint` lists what you can do with the sprints of your board. `:sprint create`, `:sprint start` and `:sprint close` go there directly. Before a sprint ends, cruisectl shows what is still open in it, also stories that your board hides, and asks where those of your board go. Stories of other boards go to their own backlogs. It ends the sprint only after everything open has left it, and only after you typed its name, because Jira can't take that back. If anything goes wrong on the way, the sprint stays open, and cruisectl names the stories that have already left it.

In the backlog, `M` lists the sprints and the backlog, to move the story or all selected ones there. If two sprints have the same name, their IDs in Jira stand beside them wherever you choose a sprint, in the backlog and in messages. To complete such a sprint, you type its name and its ID.

## Kanban boards

A board without sprints shows all of its stories in their columns. If it has a backlog, `:backlog` lists the board and the backlog, and `b` takes a story from one to the other. In a company-managed project the backlog is a column of the board, so there the story gets another status. In a team-managed project, finished stories stay on the board.

A column with a limit shows `3/4`. With `! 5/4` it has too many stories, and with `! 1 (min 2)` too few. That is only a warning, and you can still move every story.
