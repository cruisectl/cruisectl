# Guide

Press `Space` in cruisectl to search everything you can do, and `?` for all keys. The [reference](reference.md) lists the most important ones, and all commands.

## The first and the last line

The first line names the screens, with the open one in brackets. The number at My work says how much needs you, and the one at Agents how many are at work. If agents build stories by themselves, Queue has the number that isn't finished. On the right is the sprint. While a story is open, the first line has the way back, the title of the story and its state instead, and its tabs stand below.

`Tab` goes to the next screen or tab, and `Shift+Tab` to the one before. `Enter` opens what is chosen, `Esc` goes back, and `Alt+Right` goes forward again. You can also click the names. From Vim you may know `gt` and `gT`, which do the same as `Tab` and `Shift+Tab`, and `Ctrl+o`, which goes back to the page before, but not to an earlier line of the same page.

The last line begins with what you most likely want to do next with the chosen item, if there is something. The other keys that work now follow; the menu has the rest. When the data is older than ten minutes, or Jira wants no requests for now, it says so on the right.

The window needs at least 80 columns and 24 rows. In a smaller one, cruisectl only asks you to make it larger.

## The demo

The demo needs no login and no network. Type `:board`, move a card with `L`, and take it back with `u`. To see a refused change, go to `PAY-133` in the column In Review, with `l` twice and `j` once, and move it to Done with `L`. Quit with `:q`.

`:ai pay by invoice` shows how a story is written. The AI of the demo is made up.

So is what agents have done there by themselves. The Overview of `PAY-142` names what proves each criterion, and `Enter` on one opens its test or its line. On the Agent tab of `PAY-157`, a merge of the main branch isn't finished. `:saved` lists work that was put aside.

To go on with your own stories, type `:connect`. It closes the demo and opens [the setup](setup.md).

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

## Sprints

`B` or `:sprint` lists what you can do with the sprints of your board. `:sprint create`, `:sprint start` and `:sprint close` go there directly. Before a sprint ends, cruisectl shows what is still open in it, also stories that your board hides, and asks where those of your board go. Stories of other boards go to their own backlogs. It ends the sprint only after everything open has left it, and only after you typed its name, because Jira can't take that back. If anything goes wrong on the way, the sprint stays open, and cruisectl names the stories that have already left it.

In the backlog, `M` lists the sprints and the backlog, to move the story or all selected ones there. If two sprints have the same name, their IDs in Jira stand beside them wherever you choose a sprint, in the backlog and in messages. To complete such a sprint, you type its name and its ID.

## Columns

`H` and `L` move a card to the column beside it. `m` lists the other columns that a card can go to. So it can also go past one, such as when the workflow in Jira leads from To Do straight to Done. `m` works in an open story, in My work and in the backlog too.

## What was done on each day

`:report` shows what you and your agents did in the active sprint, day by day, or in the last 14 days if there is no sprint: stories you moved, commits, pull requests, reviews, answers, approved deployments and logged time. It asks Jira and GitHub, so it also has what you did outside of cruisectl. `:report 2026-12-01 2026-12-14` takes other days, 92 at most, and one date is enough for a single day. Of a longer sprint you see the last 92 days.

`h` goes to the day before and `l` to the day after, and `d` shows all days together. `Enter` opens the story or the pull request, and `o` its page. A report stays as it is until you press `R`.

If you log in to GitHub or Jira as somebody else, the report is gone and is made anew.

`y` copies the page as Markdown, and `:report save` offers a name for a file. `:report save ~/week.csv` saves it for a spreadsheet, and a name that ends with `.md` as Markdown. cruisectl asks before it replaces a file, and names the one behind a link. `:report client` leaves out agents, the IDs of commits and the names of repos, on the screen, in the copy and in the file, until you type `:report full`. Titles stay as they are, so read them before you send it to anybody.

`T` on a line with a story enters hours for it. The day of the page is filled in, but never how long it took. `Ctrl+s` logs the time in Jira, after the question that you know from the board. `Ctrl+o` puts it only into this report, and there it says that it isn't logged in Jira. `T` on such a line changes the hours, logs them after all or takes them out with `Ctrl+x`. Once Jira has them, they count only once. For a day without such a line, press `T` on one of another day and change the day in the form.

If Jira's answer gets lost, the line says that it's unclear whether Jira has the hours, and cruisectl looks for them. Press `R` after a moment to read the report again. As long as it's unclear, `T` opens what was sent, so that you don't log it twice. If no report can tell what became of it, `T` lets you take the hours out.

Hours that aren't in Jira are only in the open window, so save the report before you close it. cruisectl asks before they get lost.

### A report as text

`:report text` lets an AI turn the open page into sentences for somebody who wasn't there. It asks you before the first time and names the program and its service. The same command stops it.

Each sentence stands on entries of the page, and the links behind it come from these entries, not from the AI. cruisectl leaves out a sentence without such an entry, or with a number, a length of time, an issue, a pull request or an address that isn't there, and says how many it left out. For numbers and times in words, it knows the usual ones in English, German, French and Spanish. It also says how many entries the text doesn't tell of. Hours never go to the AI, so add them yourself if somebody needs them. An AI can still get something wrong.

`e` opens the text in your editor. `y` copies it and `:report save` saves it, as Markdown. `R` lets the AI write it anew, and cruisectl asks before that replaces your changes. `Esc` goes back to the list, which stays as it was. The text is only in the open window, so save it before you close it.

What the AI gets is in [Data and access](data-and-access.md#a-report-as-text).

If something couldn't be read, the report says so above the list. How long an agent ran is no time of work, so it never counts as such. This is what a report can't know:

- stories in projects from which your board shows nothing
- commits on a branch without a pull request, and commits whose email address belongs to no account on GitHub
- which commits an agent made if cruisectl didn't start that agent
- time that you logged for a day in the future, if the search of Jira doesn't find it yet
- approvals of a deployment that had been waiting since long before these days
- answers in a conversation that you began on your own pull request

If cruisectl never learned how one of its actions ended, the report names it only if Jira or GitHub couldn't be read completely. Otherwise it goes by what they say.

## Slides for a demo

`:demo` makes slides from what was finished in the active sprint, or in the last 14 days if there is no sprint. `:demo 2026-12-01 2026-12-14` takes other days. It suggests three to five stories and says why each of them is worth a slide. All other stories stand below.

`v` takes a slide away or gives a story one, and `J` and `K` change the order. `e` opens the text of a slide in your editor: what is better now, for whom, what to show live, and the path of a picture. At first, the title and the acceptance criteria of the story are there. `R` reads the stories again, and your choice and your texts stay.

`:demo save` offers names for a file, and `y` copies the slides as text. If an agent worked on one of the stories, cruisectl asks whether the slides say so. Your choice and your texts are only in the open window, so save them before you close it. cruisectl asks before a text gets lost.

You can end the sprint before the demo. As long as the window stays open, `:demo` then asks which slides you mean, those of the sprint that has ended or those of the next one. Press `R` once after the end, so that everything counts that was finished by then. A new window can't open the slides of a sprint that has ended.

`:demo save demo.pptx` makes a PowerPoint file, and `:demo save demo.md` a text in Markdown. For PowerPoint, install [Pandoc](https://pandoc.org) 2.17 or newer. If it isn't there or is too old, cruisectl says so and offers the text instead. The notes for the speaker have the links to stories and pull requests. These are the pull requests on your board, those that anybody merged in that time, and those of agents.

The first slide has the goal of the sprint and the stories that are to come. If a slide has a picture, it stands beside the text. cruisectl shortens a text that is too long for a slide, or says how many more criteria or stories there are, and the notes for the speaker have all of it. The text in Markdown is shortened in the same way, so that it fits on slides too. This goes by the size of the letters that Pandoc uses, so look through the slides if your template has bigger ones.

`:demo text` lets an AI write what is better now, for whom, and what to show live. It asks you before the first time and names the program and its service. The same command stops it. You choose the stories and their order, and the AI can't change that. Details, pictures and links still come from you or from the story, and where the AI wrote nothing of use, the slide stays as it was. A sentence that is too long for a title stands below the title of the story. cruisectl takes no text that has a number, a length of time, an issue or an address that the story doesn't have, or that says in the usual words that an agent built it. An AI can still get something wrong, so read the slides before others do: the list marks each "text by an AI", until you change it.

If you have changed the text of a slide, cruisectl asks whether the AI may write that one too. What you change while the AI writes always stays. What the AI gets is in [Data and access](data-and-access.md#slides-for-a-demo).

A PowerPoint file only gets pictures that are PNG, JPEG or GIF files. cruisectl says which ones it left out.

To get the look of your company, put its template at the top of your [settings file](reference.md#files), then open cruisectl again:

```toml
demo_template = "~/team/slides.pptx" # or a .potx file
```

The slides use the layouts "Title and Content" and "Two Content" of the template. If it has none with exactly these names, for example because it was made in another language, cruisectl says so, and those slides get the look of Pandoc. Rename the layouts in PowerPoint to change that.

With Pandoc before 3.8.3, the template needs at least one slide. Without one, nothing is saved, and cruisectl tells you.

The slides of the template don't get into your presentation. But the pictures on them stay in the file, where nobody sees them in PowerPoint and whoever unpacks it finds them. So use a template whose slides are empty.

A story only gets a slide if it is surely finished, so if it is in the last column of your board. These stand under "Not counted as finished", with the reason at the top of the list:

- stories with a status that has no column on your board, even if Jira counts it as done, because "Won't do" counts as done too
- stories that somebody finished only after the end of the sprint
- stories whose last change Jira hasn't taken yet

For days instead of a sprint, nobody has a list of what was finished when. So you see the finished stories on the board that changed since the first day, and some can be older. A story that moved to another project doesn't show that an agent worked on it before.

## Kanban boards

A board without sprints shows all of its stories in their columns. If it has a backlog, `:backlog` lists the board and the backlog, and `b` takes a story from one to the other. In a company-managed project the backlog is a column of the board, so there the story gets another status. In a team-managed project, finished stories stay on the board.

A column with a limit shows `3/4`. With `! 5/4` it has too many stories, and with `! 1 (min 2)` too few. That is only a warning, and you can still move every story.

## Pull requests and their stories

The sign on a card says whose turn it is, or else how the work stands. The [reference](reference.md#colors-and-signs) lists all signs. Below the title stands why, if anything is going on, and whose story it is if it isn't yours.

The board shows the open pull requests of a story, and `:work` those that wait for you. For each repo, cruisectl reads at most 100.

A pull request belongs to the story whose key is in its branch, or else in its title. A key that is only in its text is a guess, marked with `~`. If an agent works on the story by itself, cruisectl also knows which pull request it has opened for that. If that is wrong, select the pull request in `:work` or open it, and type `:link`. It offers the stories of your board, "No story", and later also to let the branch and the title decide again. This changes nothing on GitHub.

## Issues on GitHub

If your stories are [issues on GitHub](setup.md#issues-on-github-instead-of-jira), you can create them, read and edit them, comment on them, move them to another column, plan them on a Project, let an AI check with `:ready` whether they are clear, and see their pull requests. These don't work, and the key says so:

- letting an AI write issues with `:ai` or rewrite them with `:improve`, or making one of what an agent noticed
- creating, starting and completing sprints. GitHub has them in the settings of the Project.
- starting an agent for an issue. Everybody can write an issue in a public repo, and an agent does what it reads.
- logging time, because GitHub has no place for it
- your issues in `:report`
- asking about one sprint of a Project. `:report` and `:demo` take the last 14 days instead, or the days that you name.

`w` creates an issue. If your settings name several repos, choose the repo first. The form begins with the first one that takes issues, and says why it left out another. The form asks for the issue type if your organization has some, and for labels and one assignee if you may set them in that repo. Write commas between labels, because their names can have spaces; only labels that the repo already has work. If you use a Project, the issue goes onto it, with its estimate and sprint. What GitHub didn't take, cruisectl names after creating the issue. In a public repo everybody can read the issue at once, so cruisectl asks before it sends it.

If GitHub's answer gets lost, cruisectl looks for a new issue of yours in that repo with the same title and text. Two that look the same leave the choice to you.

`e` edits the title, the text, the labels and the assignee of an issue, and its estimate if it is on your Project. What your login may not change is locked, and so is the assignee if several people have the issue. GitHub can't say "only if nobody changed it since". So cruisectl reads the issue right before it saves, and shows you what others wrote if they changed the same. If somebody saves another text in the moment between, cruisectl finds it in GitHub's history afterwards and shows it to you. For the other fields it can't notice that.

For [templates of your own](#new-stories), the entry in `[[repos]]` needs `github = "shop/pay"` instead of `jira_projects`. An issue without a type gets the one for `issue`. `epic` does nothing for issues. The templates that a repo has for issues on GitHub's page aren't used.

What a move changes depends on where your columns come from:

- **The field "Status" of a Project:** cruisectl changes only that field. GitHub can then close or open the issue too, if your Project has the workflow "Auto-close issue" or shares its statuses with the issues. If it shares them and you may not change the status of the issue, the card goes back by itself. `u` brings back only the field, so an issue that the workflow has closed stays closed.
- **The statuses that GitHub has for issues in some repos:** the status. "Done" closes the issue, and another column opens it again. GitHub can't take a status away again, so nothing goes back to having none, also not with `u`. The same goes for an issue that was closed as a duplicate: you can open it here, but only GitHub's page can close it like that again.
- **Neither of them:** "Closed" closes the issue as completed, and "Open" opens it again.

The Story tab of an issue says who wrote it, and whether GitHub counts them as part of the repo: as its owner, as a member of its organization or as a collaborator. It also names others who have changed its title or its text since. In a public repo, everybody can write one.

An issue can be closed and still stand in any column but the last, for example in one of a Project. Its card, its row in the backlog and its page then say `closed on GitHub`, and the message after a move or `u` says it too. Reopen it on GitHub if it isn't done.

`p` also moves the issue of a pull request to where your team looks for reviews, as for stories of Jira. If GitHub has statuses for your issues, it often does that by itself once the pull request is no draft any more, and cruisectl then says that the issue is there already. If the pull request closes several issues, only the first one goes along, and the form names the others. An issue that can only be open or closed stays as it is.

**The order and the sprints** are those of your Project. Issues without a Project have neither. A Project has one order for all its items, so a new place in a sprint can also change where the issue is in other views of the Project. The sprints are the iterations that aren't over, and they are there once an issue is or was in one. When an iteration ends, GitHub leaves its open issues in it, and cruisectl shows them in the backlog. A closed issue stays in its sprint, because the backlog only has open ones. If you put many issues into a sprint at once and GitHub is slow, cruisectl can stop before the last ones, and says which these are. It reads the whole Project before each change, so archive there what is done if that takes too long.

A pull request belongs to the issue that it closes, as GitHub says. Otherwise a branch such as `issue-12-refunds` or `gh-12-refunds` names its issue, or a title with `#12` or `shop/web#12`. A number alone, as in the branch `12-refunds`, and an issue that is only in the text are guesses, marked with `~`. `:link` works as above.

## The changes of a pull request

The Changes tab lists the files and shows their lines. `)` and `(` go to the next and to the previous change, and so do `]c` and `[c`. Files with more than 400 changed lines and generated ones, such as lock files, begin folded. `Enter` on the name of a file folds or unfolds it, and a search looks into all of them.

A line can have characters that nobody sees, and some of them make it look different from what it is. They are shown with a name where they stand, such as `<U+202E>` for one that turns the direction of the text. So are blanks that only look like a space, such as `<U+00A0>`, also where French and Japanese texts have them. The end of a line has the name `<U+000D>` if only some of the lines there end like in files from Windows. Below the name of the file you see how many of its lines have some, also while it is folded. If its own name has hidden characters, or its old name after a move, it says so there too, but not where. A copy of the line is without hidden characters, and cruisectl says so. The blanks stay in it. That a file became executable isn't shown, because GitHub's list of files doesn't tell it.

Comments stand below the line that they are about. A resolved conversation takes one row, and a long one shows its first and its last comments. `Enter` on a comment goes to its conversation in the Review tab, where you can answer it. Comments on code that has changed since are only counted at the file.

If commits came since you last looked, the tab says so, and `d` shows only what they changed. `d` again shows everything. What you have seen is kept on this computer, for each pull request up to its newest commit. A commit counts as seen once you press a key or use the mouse while its changes are in front of you, so what comes while you are away is still new when you are back. If somebody has rewritten the branch, or GitHub no longer has the old commit, you see all changes and why. After a merge from another branch, files that the pull request itself doesn't change are left out and counted.

`e` opens the file under the cursor in your own editor, at that line. If one of your folders of the repo is at the commit that you see, your own file opens, so you can change it. Otherwise, or if you have changed that line there, you get a read-only copy of the file as it is in that commit, and cruisectl says why. While its engine runs, copies are deleted about a day later, and all of them when you log out of GitHub. A file whose name has signs that can't be shown doesn't open, because another file could have nearly the same name. cruisectl can tell the line to vi, Vim, Neovim, nano, micro, Emacs, Kakoune, Helix, VS Code, Zed, Sublime Text and some others. Other editors open the file at its start.

Before an agent's changes have a pull request, the tab shows what is new in its work folder since its branch left the main branch. That includes what isn't committed yet. While the tab is open, cruisectl looks again every half minute, because the agent can go on at any time. Below the changes it names the files that it doesn't show, and says why: they could hold a login, Git was told to skip them, or they are repos of their own, such as submodules. Files that Git ignores aren't shown, also if the agent has committed them.

`c` writes a note on the selected lines there too. It stays on this computer and stands below its lines, also when they move because the agent goes on. If the agent changes these lines, the note stands above the files instead, and goes back if the lines do. To change or delete a note, press `c` on it. Notes stay even when the work folder is gone. If the agent goes on with another branch there, they stand above the files, below the name of their branch. `C` [gives your notes to the agent](#notes-for-the-agent) that works there. One that works by itself can get them as soon as it has built something: if it is still at work, pause it first with `P` on the Agent tab. Once the branch has a pull request, your notes wait there for your review.

If a story has several pull requests or work folders, `h` and `l` go from one to the next. A work folder isn't among them while its repo has an open pull request of the story, because that shows its changes. After a merge, it is there only if its agent has gone on since. `d` and `e` need a pull request.

## Hints for a review

`:hints` in the Changes tab lets an AI look at the pull request before you review it. A right click there has it too. Before anything is sent for the first time, cruisectl asks you and names the program. [Data and access](data-and-access.md#what-is-sent-to-whom) says what it gets. `:hints` again stops it, and until you type it, no AI looks at anything.

The hints then stand above the files: what the pull request does, which criteria of the story seem done or missing, and where to look closely. `Enter` or a double click on such a place goes to its line, and the same words stand below that line in the changes. Nothing goes to GitHub, and only you see the hints.

On such a place, or on its words below the line:

- `c` turns the hint into a note on that line. The form opens with the words of the AI, so change them until they say what you mean. A hint without a line, for example about a whole file, goes into the text of your review instead. There you choose the verdict yourself.
- `x` puts the hint away, and one row stays above the files. `x` on that row brings it back. Beside a hint, `x` asks for changes as always.

GitHub gets your words only with your review, like every other note, and nothing there says that they began as a hint.

They are no review. The AI sees only the changed lines and those around them, so it can be wrong, and a pull request without a risky place can still have a mistake. What it didn't get, such as a file that looks like a login, is listed below the hints. If new commits came since, the hints say so and no longer stand at the lines. `c` still turns one into a note if cruisectl finds its line in the new changes, and says so if it can't. `:hints` looks again.

## A pull request that is too big

`:split` in the Changes tab asks an AI how a pull request could become several smaller ones. A right click there has it too. It works like `:hints`: cruisectl asks you before anything is sent for the first time, `:split` again stops it, and only you see the answer. [Data and access](data-and-access.md#what-is-sent-to-whom) says what the AI gets.

The answer stands above the files. It names the parts in the order in which they could go to the team, with their files, how many lines they change and which criteria of the story they meet. It can also say that the pull request should stay one. If two parts change the same file, nobody knows yet which lines belong to which of them, so the size is a range, such as "9 to 16 changed lines". Files and criteria that are in none of the parts are named at the end.

`:split change` lets you change the parts, and a right click on them does too. Each part stands there with its files. Choose a row with the arrow keys, then:

- `J` and `K` move a part down or up. They move a file into the next part or the one before, and past the last part into none of them.
- `r` gives a part another title, and `m` joins it with the one after it.
- `x` drops a part, or takes a file out of it. Files that are in none of the parts then are listed at the end, so you can still move them into one.
- `o` brings back what the AI proposed.

Each part should need only those above it. cruisectl doesn't check that.

`Enter` keeps your parts, for you only. There are always at least two, and at least two of them have files. If you ask with `:split` again, cruisectl asks first, because a new proposal replaces your changes. Without your yes, your parts stay as they are.

cruisectl changes nothing on GitHub and doesn't split the pull request for you. The AI sees only the changed lines and those around them, and nobody has checked that each part works without the later ones. If new commits came since, it says so, and `:split` asks again.

## Comments on a pull request

The Review tab shows all comments of a pull request by conversation: first those where somebody waits, then the answered ones, then the resolved ones. A conversation about a line shows the code that it is about. If that code has changed since, it is marked as outdated and shows the lines as they were. A suggestion is shown as a change. Comments of an AI are marked with "(AI)", yours with "(you)".

A comment can have characters that nobody sees and that make it look different from what it is. Those that turn the direction of the text, codes for the terminal and hidden letters are shown with a name where they stand, as in the Changes tab. In code and in a suggestion, every hidden character has one, and so have blanks that only look like a space. The names are only on your screen: neither an AI nor your answer gets them.

`Enter` folds a conversation or shows all of it. For the comment under the cursor:

- `c` writes an answer. A general comment has no conversation on GitHub, so the answer goes below the pull request. While you have a review on GitHub that you began and didn't send, GitHub takes no answers in conversations.
- `a` resolves the conversation, or opens it again. It only resolves what you could read: if somebody has written there or changed a comment since, it changes nothing and tells you to look again. Opening a conversation again also takes back what you said here about its comments. If GitHub doesn't let you resolve it, or there is nothing to resolve, `a` marks a comment of a person or an overview by Copilot as seen, so that it no longer counts under "Needs you". Press `a` again to take that back.
- `x` rejects a comment of an AI. You have to say why.
- If an agent that works by itself has fixed the comment of an AI, `c` offers to say so on GitHub. The form opens with the text, which names the newest commit in which the reviewer has seen the fix. Nobody sees it on GitHub until you send it, and then it stands there under your name, so read it first and change what you like. This needs the commit to be in the branch of the pull request. As soon as you have written anything below the comment, `c` opens an empty form again, also if you wrote it before the fix. Post it before you resolve the conversation with `a`: cruisectl doesn't offer it for a resolved one. For a general comment, the first line of the answer names the comment, and cruisectl knows by that line that you have posted it, so leave the line in. If two comments of the same AI begin with the same words, or cruisectl can't read all comments, it offers nothing.
- If the agent has rejected the comment, `c` offers its reason in the same way, below "This stays as it is.". Your home folder, the work folder, the logins that cruisectl knows and, unless others may read it, the story are taken out first. If that isn't possible, or cruisectl can't tell what is private, it offers nothing, and the reason stays with you. A program can't notice everything. If it doesn't fit into the window, the form says how many rows are below.
- What an agent has fixed or rejected, you can take back: with `a`, or in a conversation at a line of code with `x` and then `Ctrl+x`, since `a` resolves it on GitHub there.
- `s` gives a comment of a person to the agent that works on this pull request by itself, after a question that shows it. The [reference](reference.md#agents-that-work-by-themselves) says more.

That you have seen or rejected a comment stays on your computer, and on GitHub nothing changes. Every comment of an AI but such an overview has to be resolved or rejected before the pull request is `clean`; to have seen it isn't enough. If the AI changes the text of a comment later, what you said about the old text no longer counts. In a conversation that is resolved on GitHub, such a change isn't noticed.

An AI can begin a new conversation with a comment that you have already rejected. If it says exactly the same about the same line, your rejection counts there too, and taking it back does so for both. If the line has moved or changed since, or the words differ, the comment waits for you again.

If the AI writes something new in a conversation that you rejected, or that is resolved on GitHub, that waits for you again. Reject it, or press `a` twice to open the conversation and resolve it once more. GitHub doesn't say when a conversation was resolved, so cruisectl compares it with what it read before. It can't notice a comment that was already there when it first read the conversation as resolved. Of a conversation with more than 50 comments it reads only the first 50, so it can't notice newer ones once that is resolved. What a person writes in a resolved conversation doesn't open it again.

If you leave the form, it asks whether to keep your text. If GitHub's answer gets lost, cruisectl looks for your comment and doesn't send it a second time by itself.

## Answers prepared by an AI

`:answers` in the Review tab of your own pull request lets an AI prepare an answer to each comment of a colleague that waits for you. A right click there has it too. Before anything is sent for the first time, cruisectl asks you and names the program. [Data and access](data-and-access.md#what-is-sent-to-whom) says what it gets. `:answers` again stops it, and until you type it, no AI reads the comments.

What it says then stands below each comment, and only you see it. Nothing goes to GitHub by itself. It is one of these:

- A draft of an answer. With the cursor on it, `c` opens the form with this text. The AI has changed no code for it, and it can be wrong, so change it until it says what you mean. Nobody sees it on GitHub until you send it, and then it stands there under your name. On the comment itself, `c` opens an empty form as always.
- What it would change in the code. Nothing is changed yet.
- That only you can answer, and why.
- That nobody waits for an answer there, for example after thanks.

`x` puts what is under the cursor away, and one row stays. `x` on that row brings it back. Once you have answered on GitHub, what the AI said about the comment is gone. General comments share one place there, so after an answer to one of them, what the AI said about the others stays under "Answered" until you have answered them too or put it away.

If somebody has written there since, or the pull request has new commits, the page and the form say so, and `:answers` asks again. What the AI didn't get, such as lines that look like a key, is named too. It doesn't get comments of other AIs and of bots to answer.

## From a branch to a merge

`:pr` opens a pull request for a branch that is on GitHub. In a story, it finds the branch by its key if a workflow has run there. With `story_key = false`, type the branch yourself. The text comes from the template of the repo, and the pull request is a draft unless you choose otherwise.

To review one, open its Changes tab. `c` writes a note on the line under the cursor, or on the lines you selected with `V`. Where no note is possible, such as on the name of a file, `c` writes a comment on the whole pull request instead, and the form says why. Your notes stay on this computer until `a` or `x` sends them all in one review: `a` approves, `x` asks for changes, and you can also choose only to comment. On your own pull request, GitHub only lets you comment. If an agent has made the pull request, you can also give your notes to it, [in its terminal](#notes-for-the-agent) or [if it works by itself](reference.md#agents-that-work-by-themselves), and nobody reads them on GitHub.

If new commits came in between, your notes move along with their lines, and the form says how many have moved and which line each was on before. A note only moves if the nearest lines with words or numbers around it show that it is the same place. If those have changed too, or other code reads the same, the note is listed without a line, and `Ctrl+t` puts it into the text. Check the lines before you send: cruisectl compares only the code, not what it means.

`p` sends a pull request to the team: it is no draft any more, and the people and teams you name are asked for a review. For a draft that nobody was asked for yet, the form starts with the reviewers of your last pull request in the repo. It also names the owners of the changed files from `CODEOWNERS`, whom GitHub asks by itself, or says why they aren't known. If a draft is big, the question before it goes out says how many lines and files it has, and which files have the most. `:split` then [suggests how to split it](#a-pull-request-that-is-too-big). From which size on a change is big is up to you, see `most_lines` in the [settings of the repo](reference.md#settings-of-a-repo). You can ask Copilot too. That can cost money, so it has a field and a question of its own. If Copilot is still busy with a review, GitHub doesn't begin a second one. You get the one that is running, with its own effort, and it can be about an older commit. If Copilot can't review, for example because it isn't switched on for the repo or its quota is used up, cruisectl says why.

`p` also moves the story to where your team looks for reviews. The form asks Jira or GitHub where that is and says so, and you can choose to leave the story. The question before it names the move too, and whose story it is if it isn't yours. The story moves once GitHub is done. `u` takes the move back, but the pull request stays with the team. cruisectl finds the place by its name, such as "In Review". If there is no such name, more than one, or one that may be for another review, the story stays where it is and the form says why. Then name the status or the column as `review_column` of the repo in your settings. That is one name for each repo, so a story of another Jira project whose statuses have other names stays too. A story also stays if the link between them is a guess, if it was moved somewhere else in the meantime, or if Jira wants something for the move, such as a field. In the last case, press `p` again and name nobody: the pull request is with the team already, so only the story moves, and cruisectl shows you Jira's question. The same works after a colleague has sent the story back.

`:merge` shows the commit, the branch it goes into, whether GitHub would merge it, and the ways the repo allows. You can change the title and the text that GitHub proposes. If they have an email address, such as the one of a co-author, the form says so, because it stays in the branch for good. A merge queue decides about these itself. After the merge, cruisectl offers to delete the branch. It also offers to move the story to the last column, if this was the last open pull request of the story, the link between them isn't a guess and it went into the default branch. It does neither by itself, and it forgets the offer if you close it before. It doesn't offer to move an issue on GitHub, because GitHub itself closes those that the pull request says it closes.

Some things to know:

- Before anything goes out, a question names the pull request and the commit, and what isn't clean or not known about it. A yes means that you want it anyway.
- A review, a merge and `p` are for the commit you saw. If there is a newer one, nothing is sent. The same goes for a merge if the pull request goes into another branch by then. GitHub can't check that branch itself, so a change in the last seconds before a merge can go unnoticed.
- cruisectl never merges past the rules of a repo, and not a pull request that is part of a stack. Do that in the browser.
- One review of a pull request goes out at a time. If GitHub's answer to one got lost, the question before the next one says so first. Its notes stay until you or cruisectl have found out what became of it. A note that went out can only be changed on GitHub. If you still have it open here and write something else, that becomes a new note.
- "In the queue" isn't merged. The log says what became of it.
- Where a deployment waits, `a` and `x` are about the deployment. The code is approved in the Changes tab.

## What a pull request waits for

The card of a story and the overview say how its open pull requests stand:

- `clean`: every check has passed, nothing conflicts, and no comment of an AI is open.
- `not clean`: something has to be fixed.
- `not proven`: cruisectl can't tell, for example because a check still runs or a required one never started.

The card shows the most important reason, the overview all of them. Whether GitHub would merge is on a line of its own, because a pull request can be clean and still need an approval.

A review by Copilot only counts if it is about the newest commit and shows that Copilot has really looked at it. If it says that it couldn't, the overview shows its reason and the pull request doesn't become `clean`. You can still review and merge it yourself. Of other AIs, only their comments and the changes they ask for count. If only AIs have approved a pull request, the card and the question before a merge say so.

If a workflow run starts later on the same commit and never gets a job, for example because its file is broken, a pull request can still say `clean`. cruisectl only notices such a run once you open the pull request.

If a review or an answer takes more than two days, cruisectl calls it late, such as `waiting for Lena, late`. Weekends don't count.

## Why a story is stuck

Press `W` on a story, a pull request, a run or an agent, or click `W Why stuck` in the last line. In a small window that line may have no room for it. Then click with the right button and choose it there.

You see everything that holds it up: checks that failed or didn't start, missing reviews, open comments, conflicts, agents that ask or have stopped, and rights that you lack. What you can do something about comes first, then what others have to do, then what passes by itself. Each row names the check or the person, and since when, if anybody knows that. Below the rows stands what to do next about the chosen one.

`Enter` or a click opens the cause, such as the failed run or the comment. If only GitHub knows the reason, its page opens in the browser.

The reasons come from Jira, GitHub, Git and cruisectl itself, never from an AI. A row with `~` names something that couldn't be read, so a reason can be missing. If nothing holds the story up, the list says so.

In the demo, try it on `PAY-139` and on `PAY-151`.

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

## Terminals

`:shell` opens a shell in the folder of one of your repos. It keeps running when you leave it or close cruisectl, and `:agents` lists it. `Enter` opens it again.

The last line says where your keys go:

- **TYPING to shell in api**: to that program. `Ctrl+q` leads out, and so does `Ctrl+\` `Ctrl+n`. Press `Ctrl+q` twice within a second to send it. In Zellij, `F12` does all this instead and is the key you see, because Zellij takes `Ctrl+q` to quit. If the window is too small to show anything, `:q` closes cruisectl here as well.
- If it says nothing of this kind: to cruisectl. `i` or `Enter` types again, and `Esc` goes back to the list.

| Key | While you don't type |
|---|---|
| `i` | Type in the terminal |
| `v` | Select several items |
| `V` | Select lines |
| `y` | Copy |
| `gs` | Open its story |

Moving, `/` and `n` work there as well, also in older lines. `o` opens a link or a web address after showing you where it leads, and `R` helps if a crashed program left the terminal in a mess.

Drag to select, and use the wheel to see older lines. A program that wants the mouse gets it while you type. A program can use your clipboard only after you allow it.

If a program needs `Ctrl+q`, choose another key at the top of your [settings file](reference.md#files): Ctrl or Alt with a key, or a function key. Keys that a pasted text contains or that programs can't do without, such as `Ctrl+j` and `Ctrl+c`, are refused. If your terminal doesn't mark what you paste, only a control character that really is in the text can end typing. `Ctrl+\` `Ctrl+n` always works, unless [something else takes it first](reference.md#keys-that-other-programs-take).

```toml
leave_terminal = "f9"
```

## An agent for a story

`s` on a story starts an AI program in a terminal, which gets the story and works on it with you. It doesn't work for [issues on GitHub](#issues-on-github). The program can be Claude Code, OpenCode, Codex or Antigravity CLI. GitHub Copilot CLI can only [build a story by itself](reference.md#agents-that-work-by-themselves). An agent needs Linux, the package `bubblewrap` in version 0.8 or newer, and a repo whose settings allow it:

```toml
[[repos]]
path = "~/work/web"
jira_projects = ["PAY"] # these stories find this repo first
agents = ["claude"] # or "claude: opus" for a model, and "claude: opus#high" for how hard it thinks
```

If `agents` is missing or empty there, the form asks whether an agent may see the code of this repo. Choose one with `←` and `→`: the form says what it would see, who gets that, and what changes for your stories. `Ctrl+s` allows it and writes it into `agents`, in each folder of the repo, and the form goes on with that agent. Nothing starts until you press `Ctrl+s` once more. To take it back, take the agent out of `agents` again, in each folder of the repo. If the agent can't work on your computer, the form says why and changes nothing.

OpenCode needs version 2, the name of a model, and an API key or Ollama with a model on this computer. How to write that is [in the reference](reference.md#opencode). In the terminal, it has only this one model, and you can't switch to another. Codex needs version 0.180.0 or newer, but below 1.0, and an API key of OpenAI; an account of ChatGPT doesn't work. Without a model, as in `"codex"`, it takes the newest one, which can change with an update and cost more; `"codex: gpt-6-sol"` avoids that. Antigravity CLI, as `"agy"`, needs version 1.6.6 or newer, but below 2.0, and an [API key of Google](https://aistudio.google.com/apikey); an account of Google doesn't work. `agy models` lists the names of its models. Without one, as in `"agy"`, it takes its own choice, which can change with an update and cost more.

An agent finds Codex if it was installed with OpenAI's own installer or with npm, Antigravity CLI if it was installed with Google's installer, and GitHub Copilot CLI if it was installed with GitHub's installer or with npm. If one of them or Node.js is in another place in your home folder, such as `~/.nvm/versions/node/v22.12.0`, name that folder [in `tools`](reference.md#agents-that-work-by-themselves).

To keep the code of a repo away from AI services, allow only a model on this computer, such as `agents = ["opencode: ollama/<model>"]`, and don't set `copilot_review`. The form before the start says who gets the code, and warns you if the model is too weak. If it says that no AI service gets the code, that holds for the whole story, also if you change your settings later: Copilot isn't asked, and cruisectl asks you before an agent with a service would get the code. The agent can still reach the servers in `package_servers`, and pull requests go to GitHub as always.

In the form you can also let the agent work by itself: it then plans, builds and tests the story, opens a draft pull request and asks you when it needs you. Read [how it works](reference.md#agents-that-work-by-themselves) first. The rest of this section is about an agent in a terminal.

### Before the start

First you see the repo, the branch, the name and email address that the commits will carry, and what you tell the agent. It also gets some rules and the text of the story: `Enter` or `→` on that row shows them all. The form begins with the repo that has the project of the story in `jira_projects`. Only the story for a missing guide that [`:repos`](reference.md#what-your-repos-lack) makes begins with the repo in its title, and the form then says which one your settings have first. It stays with that one if you allow only models on this computer there and others in the repo of the title. It also stays where an agent has worked on the story already. If the folder of a repo is missing, for example because its disk isn't connected, the repo keeps its place and the form says so. No agent starts there, and you can choose another repo with `→`. If the repo has no `github` in your settings, the form shows the folder instead of its name. If the agent still needs a login or a key, or its conversation can't go on once it has ended, the form says so. Change the instructions as you like, also in your editor with `Ctrl+e`. The text of the story comes from Jira and can't be changed there. `Ctrl+s` starts the agent, and so does the last row. If the story, the branch or your settings changed meanwhile, nothing starts and you see the form again. `Esc` closes it and keeps your words until you close cruisectl.

If the story isn't where the work is on your board, it moves there once the agent has started. The form says so and lets you turn that off, and `u` undoes it. A story in the backlog stays there: the form says so, and why. After you move a story there yourself, the message offers **Start an agent**. It never starts an agent by itself.

If the repo has a `setup` or `copy_files` in your settings, the form names them, also which files may hold secrets. The setup runs before the agent starts and can take a while; you can close the form meanwhile. If it has no `setup`, the form may suggest a command from the repo, which only runs if you choose it. [Prepare a repo](reference.md#prepare-a-repo) says more.

If something in the repo makes it harder for agents, such as tests that fail before anything has changed, the form has a line **Check**. It never stops the start, only a missing sandbox does. `:repos` shows [what your repos lack](reference.md#what-your-repos-lack) and what to do.

### What it asks you

The agent works in a sandbox, in a folder and on a branch of its own. A new branch begins with the newest commit of the main branch; if there already is one for the story, the agent goes on with it. It asks you in its terminal before it changes files or runs commands. Claude Code doesn't ask for commands that only read, or for what its settings in the repo allow, so look at `.claude/settings.json` there if others can change it. OpenCode asks for every command until you answer "always", which counts until the agent ends. It gets no settings, plugins or MCP servers, neither yours nor those of the repo. If it wouldn't ask, the agent doesn't start. Codex first shows the folder: choose **Open restricted**. It then asks for every command and every change of a file. "Don't ask again" counts until the agent ends. If you say yes to a program that keeps running, such as a shell, the agent can type into it without another question. It also looks at pictures without asking. Codex gets no settings or MCP servers, and isn't told about skills, but you can still call one of the repo with `$` and its name. It doesn't start either if it wouldn't ask. Antigravity CLI asks for every command and every change of a file until you choose an answer that counts for longer, which it does until the agent ends. If you say yes to a program that keeps running, such as a shell, the agent can type into it without another question. It starts in an empty folder, and its commands run in the one of the story. So it gets no settings, hooks, plugins, MCP servers or skills, neither yours nor those of the repo, and no search on the web. It doesn't start either if it wouldn't ask. What an agent can reach, and when settings of a company stop it, is [in the reference](reference.md#what-agents-and-tests-can-reach).

If the main branch has moved on since the branch of a story began, the form says so. If the branch has nothing of its own, it begins again with the newest commit, and its old folder goes to the trash for at least two weeks. `:saved` lists it.

The first time, the agent needs a login of its own, unless its model runs on this computer. cruisectl then shows you the command for that, and `Ctrl+y` copies it.

In a terminal, Claude Code asks at each start whether you trust the folder, also when it goes on with an earlier conversation. cruisectl doesn't answer that for you: after a yes, commands in the settings of the repo run without a question, and the agent before can have changed those settings. The other questions of its first start don't come.

Claude Code usually signs commits and pull requests with a line about itself. Here it doesn't, unless the settings of the repo ask for it.

### Commits from before

An agent keeps its commits in a Git folder of its own, and the next agent for the story goes on with it. If that folder has something that isn't on the branch, for example commits that you took out with `git reset`, no agent starts. The form names these commits. `Ctrl+f` starts the agent with a fresh Git folder and without them. Two cases can't be told from new work of the agent, so there the commits come back: if you delete the branch and make it again, and once Git has forgotten that they were on the branch, after 30 days at the earliest.

To get the commits back instead, go to the work folder that the form names; a small window has no room for that, so make it larger. All that lies in the folder gets committed on the way. So look with `git status` first, and move away what doesn't belong in the repo, such as a file with a password. Then run these commands. If Git finds nothing to commit, go on with the merge.

```sh
git add --all
git commit -m agent
git merge refs/agent/head
```

The old Git folder goes to `git/old` in your [data folder](reference.md#files). It isn't deleted while it has commits, a stash or staged files that are nowhere else. cruisectl tells you once where it is: in the entry of the agent in `:agents`, or in the form if no agent could start. `:saved` lists it too. To get something from it, go to the work folder of the story. `git ls-remote <old folder>` lists what is there, `git fetch <old folder> <branch>` gets a branch as `FETCH_HEAD`, and `git fetch <old folder> refs/stash` gets the stash, for `git stash apply FETCH_HEAD`. Run no Git command inside of the old folder: the agent could write its settings, and Git starts programs that they name.

### While it works

- Read its files as much as you like, but don't commit or switch branches in its folder. If you do, cruisectl stops the agent, because its files would get mixed up.
- Only one agent works on a branch. A second one has to wait until the first one has ended.
- `:agents` lists it, also after you closed cruisectl.

### Notes for the agent

You can give it your notes on lines, all in one message, also before its work is in a pull request. Write them in the Changes tab with `c`, as for a review, and press `C` there or on the Agent tab of the story. `Space` or a click leaves a note out or takes it along, and `Ctrl+s` shows the message as the agent gets it. After your yes, the text stands in its terminal, behind anything that you had typed there, and it goes to the agent when you press `Enter`. That doesn't work while the agent asks you something: answer it first. Not every agent tells cruisectl when it asks, and it doesn't see whether the menu of a usage limit is open. The question says so then, and you have to look. An agent only gets notes on its own work folder and on pull requests in its own repo.

None of these notes gets to GitHub, neither now nor with a later review. cruisectl can't see what the agent makes of them, so they stay in the list of `C` as "given". If the change of the pull request shows it, the list also says whether their lines are the same, may have changed or aren't in the change any more. Take one along to give it again, or delete it with `x`.

### After its end

After its end, its commits get onto the branch in that folder. Files that it didn't commit stay there too, and the next agent for the story goes on with them. If you both made commits, nothing is merged; the entry in `:agents` tells you the commands for it. They first commit all that lies in the folder, because the files of the agent are there already and Git would refuse to merge over them. So look with `git status` first, and move away what doesn't belong in the repo, such as a file with a password: the next push takes everything along, and what was committed once stays in the history even if a later commit deletes it. If Git then finds nothing to commit, go on with the merge. An entry with **note** has something to say: select it, or open it. cruisectl pushes nothing before you say so.

### Push its branch

`p` on an agent that has ended pushes its branch, but first you see what that sends. cruisectl takes over the last commits of the agent, fetches from GitHub, and looks for the logins of your agents, for the pictures of [trials](reference.md#let-an-agent-try-the-app) that it still has and for [weakened checks](reference.md#agents-that-work-by-themselves). The page then shows:

1. Each check that is weaker on the branch than on the main branch, with the text before and after. A later push of the same branch names them again. It can't find everything, so look at the tests yourself too.
2. The titles of the newest commits that go to GitHub, and how many there are.
3. How many files have changes that are in no commit. They stay in the work folder.

Read it to its end, with `PgDn`. If no check is weaker, `y` pushes. Otherwise press `a`, write why that is fine, in at most 300 characters, and push with `Ctrl+s`. Your reason stays on this computer, with the agent in `:agents`. The pull request says nothing about it or about the weakened checks, so tell your team yourself.

If the connection breaks while GitHub gets the commits, nobody knows whether they arrived. The agent in `:agents` says so then and keeps your reason. Press `p` again: if GitHub has them, the note and the log say that they were pushed. If not, you can send them again. The page then says that this brings them back if somebody has deleted them on GitHub in between. If cruisectl has seen there that they were deleted, it leaves that push to you.

Right before the push, cruisectl looks once more. If something else would go to GitHub by then, you see that first. If it can't tell for sure what it would send, it pushes nothing and says why. It never pushes the main branch and never with force. If GitHub has commits on the branch that yours lacks, merge them into yours first. Afterwards, open the pull request with `:pr` on the story. If you push with your own Git instead, nobody looks for weakened checks or logins.

### Stop it or go on

`x` in `:agents` stops an agent. The question before that says how many changes are not committed, where a new folder counts as one, and how many commits aren't pushed. If GitHub doesn't answer within a few seconds, what cruisectl last heard from it counts. They stay in the work folder. Files that Git ignores don't count, and nobody looks into submodules or further worktrees; the question says if there are any. Only the temporary folder of the agent is deleted at its end, so what it has put there is gone. If cruisectl can't find out what is open, it says so.

`r` on an agent of Claude Code that has ended goes on with its conversation, in the same folder. That also works after a restart of the computer. The agent is told nothing new, so write in its terminal what it should do next. It starts with the model that your settings name now, and only if they still allow it for the repo. The others can't go on, and of a conversation with Codex or Antigravity CLI nothing is kept. Start a new agent for the story instead, which finds the files as they are.

### When an agent needs you

A story is in **Needs you** when its agent asks something, is done with its turn, has finished, failed or stalled, or has stopped at a usage limit. cruisectl also sends a [notification](#notifications) to your desktop, but not about an agent that you are typing to.

### Notifications

cruisectl sends a notification to your desktop, even while no window of it is open:

- An agent needs you.
- Somebody asks you for a review. If they only ask a team that you are in, nothing is sent.
- A colleague comments on your pull request, wants changes, or has approved it and nobody else has to answer. Comments of an AI or a bot don't count.
- A pipeline fails, on one of your open pull requests or on the default branch of a repo in your settings. While an agent works on the story, it takes care of its pipelines and of the changes that colleagues want, so nothing is sent.

It only names the story and says why, such as "PAY-1: claude asks you" or "PAY-1: a colleague commented". Without a story, you see the repo, such as "pay#88" for a pull request or "pay" for a pipeline on the default branch. **Needs you** and the pull request show the rest.

Every open window of cruisectl shows the same at the bottom. Press `gm` or click the message to open the agent, the story, the pull request or the pipelines. `gm` still works when the message is gone. While you type in a program or in a form, leave it first. The message goes once you have read it, or once nobody waits for you there any more. A window doesn't tell you what you have open in it already, and an answer to something that you did always comes first.

cruisectl reads GitHub every 20 seconds while a window of it is open, and every 2 minutes otherwise, so news from there takes that long. What happened before the engine started isn't sent, and neither is what happened before cruisectl read a repo for the first time.

This needs the program `notify-send`, which is in the package `libnotify-bin` or `libnotify` on most systems, and an engine that was started from your desktop. Without them, you see the news only in the windows of cruisectl. To turn both off, put this at the top of your [settings file](reference.md#files):

```toml
notifications = false
```

Or choose what you want to hear of, with this table in place of that line. What you leave out stays on. Like every `[table]`, it has to come after the settings that belong to none, such as `mouse`:

```toml
[notifications]
needs_me = true    # An agent asks, is done with its turn, has stalled or is at its limit
finished = true    # An agent has finished
failed = true      # An agent failed
reviews = true     # A review is wanted, or your pull request got a yes or a wish for changes
comments = false   # A colleague commented on your pull request
pipelines = false  # A pipeline failed
```

What a colleague writes together with a yes or a wish for changes belongs to `reviews`, not to `comments`.

With `sounds` in the same table, you also hear them. There is one sound for what needs you, which includes reviews and comments, one for an agent that has finished, and one for what failed, which includes pipelines. When several notifications come at the same moment, you hear only the most urgent one:

```toml
[notifications]
sounds = true
```

Or choose them in a table of their own in place of that line, with a file of your own or `false` for none. What you leave out has the usual sound:

```toml
[notifications.sounds]
needs_me = "~/sounds/hello.oga"
finished = false
```

This needs `paplay`, which is in the package `pulseaudio-utils` or `libpulse` on most systems, or `pw-play` of PipeWire. If you have neither, you hear nothing, also not the sound that your desktop may have for notifications. Files such as `.wav`, `.oga` and `.flac` work, and a sound ends after five seconds. If your file can't be played, you hear the usual sound.

cruisectl plays the sounds itself, so you also hear them while your desktop is set to "do not disturb". They come from the computer that the engine runs on, so you don't hear them over SSH.

With `quiet` in the table, you get neither notifications on your desktop nor sounds during these hours, every day:

```toml
[notifications]
quiet = "22:00-07:00"
```

For a meeting, press `Q` or type `:mute`. Then you get neither, and no news at the bottom of a window, until you press `Q` again or click `muted` at the top, also after a restart.

What happens during quiet hours or while notifications are muted isn't sent afterwards, but the lists in cruisectl show it.

The same news about the same agent or pull request comes at most every two minutes. All pipelines that fail for one commit are one notification, and a default branch that stays red is told once, until the workflow passes again. When more than three things happen at once, or while your desktop is slow to show notifications, they become one, such as "4 agents need you" or "5 things need you".

### Usage limits

Claude Code tells cruisectl when it has reached a usage limit. You then see its own words in `:agents` and in the story, often with the time when the limit ends. In its terminal, Claude Code shows a menu once for each limit. There you can choose **Wait here, then continue automatically** to let it go on by itself just this once. cruisectl doesn't notice that choice, so the story stays in **Needs you**. Or close the menu, and tell the agent to go on once the limit is over. `/rate-limit-options` opens the menu again.

Claude Code can also always go on by itself, for limits of your claude.ai plan that end within a day. If you want that, put this at the top of your settings file. It counts for agents that you start or go on with after that, and needs Claude Code 2.1.234 or newer:

```toml
continue_after_limit = true
```

While such an agent waits, its story isn't in **Needs you**. It comes back there if the agent needs you after all:

- You typed in its terminal, which can end the wait.
- It reached the limit again after it went on three times by itself.
- Your computer slept while the limit ended. Then press `Enter` in its terminal.
- The limit is only for one kind of model, such as Opus. Claude Code doesn't always wait for those.
- cruisectl has heard nothing for more than a day.

cruisectl can't tell when OpenCode, Codex or Antigravity CLI has reached a usage limit, so it can look quiet or stalled then. So does Claude Code if its hooks are off, through your company or through `disableAllHooks` in your settings or those of the repo.

## Panes and tabs

`:agents` can show several sessions, shells and stories side by side, so you can follow them at once. The keys are those of Vim. The thick line stands above the pane that has them. Press `Ctrl+w` and look at the last line: it says what can follow. You may keep `Ctrl` pressed for the second key.

While you type, `Ctrl+w` goes to the program. `Alt` with `h`, `j`, `k` or `l` goes to the pane on that side then as well, and you type on there. On a side without a pane, nothing happens and the program doesn't get the key either. If only one pane is on show, the program gets these keys. In tmux, in GNU Screen and over SSH it gets them too, because an `Esc` with an `h` soon after it can look like `Alt+h` there: press `Ctrl+q` first. Only a terminal that tells the two apart, such as Kitty, keeps the short way. If a program needs one of these keys, give `pane_left`, `pane_down`, `pane_up` or `pane_right` [another key](reference.md#your-own-keys) with `Alt`.

To see two sessions side by side, choose the first one in the list and press `Ctrl+w v`. Go back with `Ctrl+w h`, choose the next one and press `Ctrl+w v` again.

| Key | What it does with panes |
|---|---|
| `Ctrl+w h` or `Alt+h` or `Ctrl+w Left` | Left pane |
| `Ctrl+w j` or `Alt+j` or `Ctrl+w Down` | Pane below |
| `Ctrl+w k` or `Alt+k` or `Ctrl+w Up` | Pane above |
| `Ctrl+w l` or `Alt+l` or `Ctrl+w Right` | Right pane |
| `Ctrl+w w` | Next pane |
| `Ctrl+w W` | Previous pane |
| `Ctrl+w p` | Pane from before |
| `Ctrl+w v` | Split to the right |
| `Ctrl+w s` | Split below |
| `Ctrl+w n` | New pane below |
| `Ctrl+w q` or `Ctrl+w c` | Close the pane |
| `Ctrl+w o` | Close other panes |
| `Ctrl+w z` | Full screen and back |
| `Ctrl+w H` | Move the pane left |
| `Ctrl+w J` | Move the pane down |
| `Ctrl+w K` | Move the pane up |
| `Ctrl+w L` | Move the pane right |
| `Ctrl+w x` | Swap with next pane |
| `Ctrl+w >` | Wider pane |
| `Ctrl+w <` | Narrower pane |
| `Ctrl+w +` | Taller pane |
| `Ctrl+w -` | Shorter pane |
| `Ctrl+w =` | Equal panes |
| `Ctrl+w 1` | Panes in columns |
| `Ctrl+w 2` | Panes in rows |
| `Ctrl+w 3` | Panes in a grid |
| `Ctrl+w 4` | One large pane |
| `Ctrl+w t` | New tab for panes |
| `Ctrl+w T` | Pane to a new tab |
| `Ctrl+w g t` | Next tab of panes |
| `Ctrl+w g T` | Tab of panes before |
| `Ctrl+w a` | Choose this pane |
| `Ctrl+w b` | Type in chosen panes |

`Ctrl+w v`, `Ctrl+w s` and `Ctrl+w t` open the session that you have chosen in the list. If none is chosen, or if you are in a session or a story, they ask what to open: another session, a new shell or the list. `Ctrl+w n` always asks.

`:vs`, `:sp` and `:q` do the same as `Ctrl+w v`, `Ctrl+w s` and `Ctrl+w q`. On the last pane, `:q` leads back to the list of sessions, and from there it closes cruisectl.

The list, each session and each story are open only once. If you open one that is already in a pane, you go there. In a pane, `Enter` opens what is chosen in the list, `gs` opens its story, and `Esc` leads back to the list. Closing a pane ends nothing: the session keeps running and stays in the list. A number before a size key is the number of columns or rows.

The title of a pane says what runs there and how it is. **NEEDS YOU** marks one that waits for you. In a window with fewer than 100 columns, panes that lie side by side are shown one at a time, and all of them come back when the window grows. If two sessions have the same name, both get a number, such as **shell in api 2**, and keep it.

Your panes and tabs are there again after a restart of cruisectl, without those whose program has ended. Nothing is started or typed because of that. If the disk is slow, closing can take up to ten seconds, and `Ctrl+C` ends the wait. If your panes could not be saved, cruisectl says so in the shell. If the disk doesn't answer at all, you get the shell back once it does.

To type into several sessions at once, choose each with `Ctrl+w a` and turn it on with `Ctrl+w b`. As long as **TYPING to 3 sessions** is shown, all of them get your keys. It ends when one of them is out of view or has ended, when you go to another tab, and with cruisectl. A paste that could run something asks first and names all of them.

With the mouse, a first click chooses a pane. Drag a border to resize, a title to move its pane, or a session from the list to open it where you drop it. On the edge of a pane it gets a place of its own, and in the middle it takes the place of what is there, which keeps running. A session that is open in another pane moves. `Esc` cancels.

## The mouse

Everything on the screen can be clicked, and nothing needs a mouse. A click selects and a double click opens. A right click lists what you can do with a story, or with all selected ones, and the wheel scrolls what is under the pointer. Drag a card to another column, or a story of the backlog to another place or onto the name of a sprint; `Esc` cancels. While you hold a story, a label at the pointer says what a drop does, `≡` marks where the story came from, and a line shows where it would go. At the edges, the board and the backlog scroll. To select text, hold `Shift`; in some terminals it is another key. To turn the mouse off, put this at the top of your [settings file](reference.md#files):

```
mouse = false
```
