# Slides for a demo

`:demo` makes slides from what was finished in the active sprint, or in the last 14 days if there is no sprint. `:demo 2026-12-01 2026-12-14` takes other days.

## Choose the stories

`:demo` suggests three to five stories and says why each of them is worth a slide. All other stories stand below.

| Key | What it does |
|---|---|
| `v` | Takes a slide away, or gives a story one |
| `J` and `K` | Change the order |
| `e` | Opens the text of a slide in your editor: what is better now, for whom, what to show live, and the path of a picture. At first, the title and the acceptance criteria of the story are there |
| `R` | Reads the stories again. Your choice and your texts stay |
| `y` | Copies the slides as text |

Your choice and your texts are only in the open window, so save them before you close it. cruisectl asks before a text gets lost.

### If the sprint ends before the demo

As long as the window stays open, `:demo` asks which slides you mean, those of the sprint that has ended or those of the next one. Press `R` once after the end, so that everything counts that was finished by then. A new window can't open the slides of a sprint that has ended.

### Which stories count as finished

A story only gets a slide if it is surely finished, so if it is in the last column of your board. These stand under "Not counted as finished", with the reason at the top of the list:

- stories with a status that has no column on your board, even if Jira counts it as done, because "Won't do" counts as done too
- stories that somebody finished only after the end of the sprint
- stories whose last change Jira hasn't taken yet

For days instead of a sprint, nobody has a list of what was finished when. So you see the finished stories on the board that changed since the first day, and some can be older. A story that moved to another project doesn't show that an agent worked on it before.

## Save the slides

- `:demo save demo.pptx` makes a PowerPoint file. It needs [Pandoc](https://pandoc.org) 2.17 or newer. If that isn't there or is too old, cruisectl says so and offers the text instead.
- `:demo save demo.md` makes a text in Markdown.
- `:demo save` offers names for a file.

If an agent worked on one of the stories, cruisectl asks whether the slides say so.

**What is on them:** the first slide has the goal of the sprint and the stories that are to come. If a slide has a picture, it stands beside the text. A PowerPoint file only gets pictures that are PNG, JPEG or GIF files, and cruisectl says which ones it left out.

**The notes for the speaker** have the links to stories and pull requests. These are the pull requests on your board, those that anybody merged in that time, and those of agents.

**Long texts:** cruisectl shortens a text that is too long for a slide, or says how many more criteria or stories there are. The notes for the speaker have all of it. This goes by the size of the letters that Pandoc uses, so look through the slides if your template has bigger ones.

## Let an AI write the text

`:demo text` lets an AI write what is better now, for whom, and what to show live. It asks you before the first time and names the program and its service. The same command stops it. [Data and access](data-and-access.md#slides-for-a-demo) says what the AI gets.

- **What stays yours:** you choose the stories and their order. Details, pictures and links still come from you or from the story. What you change while the AI writes always stays. If you have changed the text of a slide before, cruisectl asks whether the AI may write that one too.
- **What cruisectl checks:** it takes no text that has a number, a length of time, an issue or an address that the story doesn't have, or that says in the usual words that an agent built it. Where the AI wrote nothing of use, the slide stays as it was.

An AI can still get something wrong, so read the slides before others do: the list marks each "text by an AI", until you change it.

## The look of your company

Put a template at the top of your [settings file](settings.md), then open cruisectl again:

```toml
demo_template = "~/team/slides.pptx" # or a .potx file
```

- **Use a template whose slides are empty.** Its slides don't get into your presentation. But the pictures on them stay in the file, where nobody sees them in PowerPoint and whoever unpacks it finds them.
- **The layouts:** the slides use "Title and Content" and "Two Content" of the template. If it has none with exactly these names, for example because it was made in another language, cruisectl says so, and those slides get the look of Pandoc. Rename the layouts in PowerPoint to change that.
- **With Pandoc before 3.8.3,** the template needs at least one slide. Without one, nothing is saved, and cruisectl tells you.
