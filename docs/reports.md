# Reports

What was done on each day of a sprint, as a list or as text. For a demo, make [slides](slides.md).

## Open a report

`:report` shows what you and your agents did in the active sprint, day by day, or in the last 14 days if there is no sprint:

- stories you moved, and logged time
- commits, pull requests, reviews and answers
- approved deployments

It asks Jira and GitHub, so it also has what you did outside of cruisectl. `:report 2026-12-01 2026-12-14` takes other days, 92 at most, and one date is enough for a single day. Of a longer sprint you see the last 92 days.

| Key | What it does |
|---|---|
| `h` and `l` | Go to the day before and to the day after |
| `d` | Shows all days together |
| `Enter` | Opens the story or the pull request |
| `o` | Opens its page in the browser |
| `T` | [Enters hours](#hours) |
| `y` | Copies the page as Markdown |
| `R` | Reads everything again. Until then, the report stays as it is |

If you log in to GitHub or Jira as somebody else, the report is gone and is made anew.

## Save or send it

`:report save` offers a name for a file. `:report save ~/week.csv` saves it for a spreadsheet, and a name that ends with `.md` as Markdown. cruisectl asks before it replaces a file, and names the one behind a link.

`:report client` leaves out agents, the IDs of commits and the names of repos, on the screen, in the copy and in the file, until you type `:report full`. Titles stay as they are, so read them before you send it to anybody.

## Hours

`T` on a line with a story enters hours for it. The day of the page is filled in, but never how long it took. For a day without such a line, press `T` on one of another day and change the day in the form.

- **`Ctrl+s`** logs the time in Jira, after a question.
- **`Ctrl+o`** puts it only into this report, and there it says that it isn't logged in Jira. `T` on such a line changes the hours, logs them after all or takes them out with `Ctrl+x`.

Hours that aren't in Jira are only in the open window, so save the report before you close it. cruisectl asks before they get lost.

If Jira's answer gets lost, the line says that it's unclear whether Jira has the hours, and cruisectl looks for them. Press `R` after a moment to read the report again. As long as it's unclear, `T` opens what was sent, so that you don't log it twice. If no report can tell what became of it, `T` lets you take the hours out.

## A report as text

`:report text` lets an AI turn the open page into sentences for somebody who wasn't there. It asks you before the first time and names the program and its service. The same command stops it. [Data and access](data-and-access.md#a-report-as-text) says what the AI gets.

| Key | What it does |
|---|---|
| `e` | Opens the text in your editor |
| `y` | Copies it. `:report save` saves it, as Markdown |
| `R` | Lets the AI write it anew. cruisectl asks before that replaces your changes |
| `Esc` | Goes back to the list, which stays as it was |

The text is only in the open window, so save it before you close it.

**What cruisectl checks:** each sentence stands on entries of the page, and the links behind it come from these entries, not from the AI. cruisectl leaves out a sentence without such an entry, or with a number, a length of time, an issue, a pull request or an address that isn't there. For numbers and times in words, it knows the usual ones in English, German, French and Spanish. It says how many sentences it left out, and how many entries the text doesn't tell of. An AI can still get something wrong.

Hours never go to the AI, so add them yourself if somebody needs them.

## What a report can't know

If something couldn't be read, the report says so above the list. How long an agent ran is no time of work, so it never counts as such. These are missing:

- stories in projects from which your board shows nothing
- commits on a branch without a pull request, and commits whose email address belongs to no account on GitHub
- which commits an agent made if cruisectl didn't start that agent
- time that you logged for a day in the future, if the search of Jira doesn't find it yet
- approvals of a deployment that had been waiting since long before these days
- answers in a conversation that you began on your own pull request

If cruisectl never learned how one of its actions ended, the report names it only if Jira or GitHub couldn't be read completely. Otherwise it goes by what they say.
