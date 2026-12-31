# The pull request of an agent

What cruisectl writes into a pull request of an agent that [works by itself](agents.md) and into its commits, and what stays private.

## What the pull request says about the story

**In a public repo, the story stays private.** The same goes if GitHub doesn't say whether a repo is public. No title, text, commit or name of a branch has the texts of the story or its address:

- The title is one of the agent, in the form that you set but without the key.
- cruisectl takes the texts of the story out of what the first agent says, also if they are hidden in the signs of Markdown: the title, the criteria, the sentences of the description, the titles of subtasks and linked stories, and the address. What you have told the agent is treated the same way.
- Criteria have only their numbers. A test, a line or a check is only named if it shows that the criterion is met.
- Of the review, only the places of the findings and what became of them are shown, without any words or reasons.

A few usual words can be missing in the text, because cruisectl also looks for parts of the story. Titles of subtasks and linked stories with two short words, such as "Unit tests", stay. If somebody could still read one of the texts there, such as the title, or six words of the story in a row, the words of the agent are left out.

**cruisectl can't notice if the agent tells the story in other words.**

Only the key of the story is shown, in the name of the branch and in the part of cruisectl. If you want colleagues to read about the story, set `public_story` in all folders of the repo.

### Leave the key out

If others shouldn't see the keys of your stories, for example because your Jira is private, set `story_key = false` before you hand over a story. The key is then left out of the branch, the commits, and the title and text of the pull request, also in a private repo. The keys of other stories in the same project go too.

- `branch` and `pr_title` can't have `{key}` in them then. Without `branch`, a branch is called `{type}/{title}` with a short code, as in `feat/pay-by-card-3f2a`. If the title has to stay private too, or if a branch can't have its letters, only a longer code is there, as in `feat/change-1a2b3c4d`.
- **Look for the key in the code yourself.** An agent that works by itself is told to write none there, but cruisectl doesn't check it. An agent in a terminal isn't told and writes its commits by itself, so look at those before you push them. `:pr` then proposes a title and a text without the key.
- Branches and commits that are there already keep their names.
- cruisectl knows which story the pull request belongs to as long as the story is in `:queue`. After that, and in the cruisectl of a colleague, choose the story with `:link`.

## How it is opened

After the tests, cruisectl pushes the branch and opens a pull request, always as a draft and without asking anybody for a review. If the repo allows no drafts, it opens none and asks you.

- It never pushes to the main branch, never with force and never over a commit of somebody else.
- It stops if you are logged in to GitHub as somebody else than when the story began. Git has a login of its own, which cruisectl can't compare.
- Without the right `workflow`, Git can't push changes of workflows. cruisectl shows the command that adds it.
- If you have opened a pull request for the branch already, cruisectl takes that one and only adds its own part below your words. If it was closed or is of somebody else, cruisectl asks.

## The title

The title is the one of the story, in the form that you set or that the repo uses. The commits have the same. `{type}` is the type of the story on your board, or the one it had when you handed it over if it has left the board. If GitHub can't be reached when something is committed, the commit tells nothing about the story, as in a public repo.

If a check refuses the title, cruisectl changes it once, for example from "Pay by card" to "feat: pay by card". It knows such a check by its name, such as "PR title", or by its first error if that quotes the whole title. In these cases it leaves the title as it is and asks you:

- The check refuses the new title too, failed for another reason or ran out of time.
- You have set `pr_title`.
- Somebody else has changed the title, or the pull request is ready for review by then.

## The description

**The template of the repo comes first.** The agent writes below its headings, but ticks no boxes. What it says about the change goes below the first heading that asks for a summary, such as "Summary" or "Description". Hints of the template go where it has written something, and a comment that may be for a tool stays.

A paragraph with which an agent program signs its work is left out, unless it answers a question of the template about AI.

**Below it is the part of cruisectl:**

- who wrote the change, and whether the tests passed
- which weakened checks you have accepted and why
- [what shows that each criterion is met](follow-agents.md#in-the-pull-request), and how many criteria [work in the running app](try-the-app.md)
- what the second agent has found and what became of it, with your reason if you left a finding
- what the first agent says about the change, if that doesn't stand above already

Secrets that cruisectl knows, your home folder and the work folder are taken out.

You can edit the description:

- The part of cruisectl stands between two marks. If somebody changes that part or deletes it, cruisectl changes nothing in the description any more.
- After a repair, cruisectl updates the words of the agent. If somebody has changed anything outside of cruisectl's part, such as a box, all of that stays as it is, and cruisectl's part says that the text around it can be about an older commit. Once somebody puts the old text back, new words go in there again.

## Names in the commits

Commits carry the name and email address that the settings of Git say for your own folder of the repo, also if you set them only there or with `includeIf`. The form before the start shows them, and everybody who can see the repo can read them. If cruisectl can't read these settings, it commits nothing.

- **Another address for one story:** run `git config user.email` in its work folder. If cruisectl makes that folder anew within two weeks, the new one keeps the address. If it can't read what it has put aside, it makes no new folder and says so.
- **Your own commits in a work folder:** Git looks only at the settings of that folder and at your general ones. So set the address there too if the repo has one of its own.
- **Several folders of a repo in your settings:** the first one counts for every story.
- **Changed settings** count for the next commit of cruisectl. With `includeIf "onbranch:…"`, it matters which branch you have checked out in your own folder at that moment. An agent that commits itself keeps the names from its start, so start it again.
- **Variables** such as `GIT_AUTHOR_EMAIL` don't count, for agents neither. Without a name or an address, the Git of an agent refuses to commit.
- **Signed commits:** with `commit.gpgSign`, cruisectl signs with the key and the program from your general settings. If the repo or the work folder names another key, format or program, the commits have no signature.

## The name of the branch

Agents in a terminal get branches with the same names. If the last agent on a story worked on a branch with another name, which can have the title in it, the next one in a terminal goes on there. An agent that works by itself doesn't, because it would push that name.
