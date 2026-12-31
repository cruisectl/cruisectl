# Reports and slides

What was done in a sprint, as a list, as text or as slides.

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
