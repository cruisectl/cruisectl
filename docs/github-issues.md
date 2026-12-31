# Issues on GitHub

Your stories can be issues on GitHub instead of stories in Jira. [Setup](setup.md#issues-on-github-instead-of-jira) says how to connect them.

You can create, read and edit issues, comment on them, move them to another column, and plan them on a Project. An AI can check with `:ready` whether they are clear, and you see their pull requests.

## What doesn't work

The key for these says so:

- letting an AI write issues with `:ai` or rewrite them with `:improve`, or making one of what an agent noticed
- creating, starting and completing sprints. GitHub has them in the settings of the Project.
- starting an agent for an issue. Everybody can write an issue in a public repo, and an agent does what it reads.
- logging time, because GitHub has no place for it
- your issues in `:report`
- asking about one sprint of a Project. `:report` and `:demo` take the last 14 days instead, or the days that you name.

## Create an issue

`w` opens the form. If your settings name several repos, choose the repo first. The form begins with the first one that takes issues, and says why it left out another.

- **Issue type:** if your organization has some.
- **Labels and one assignee:** if you may set them in that repo. Write commas between labels, because their names can have spaces. Only labels that the repo already has work.
- **Estimate and sprint:** if you use a Project. The issue then goes onto it.

In a public repo everybody can read the issue at once, so cruisectl asks before it sends it. What GitHub didn't take, cruisectl names afterwards.

If GitHub's answer gets lost, cruisectl looks for a new issue of yours in that repo with the same title and text. If two look the same, you choose.

### Templates

For [templates of your own](stories.md#templates), the entry in `[[repos]]` needs `github = "shop/pay"` instead of `jira_projects`. An issue without a type gets the one for `issue`. `epic` does nothing for issues. The templates that a repo has for issues on GitHub's page aren't used.

## Edit an issue

`e` edits the title, the text, the labels and the assignee, and the estimate if the issue is on your Project. What your login may not change is locked, and so is the assignee if several people have the issue.

cruisectl reads the issue right before it saves, and shows you what others wrote if they changed the same. GitHub can't say "only if nobody changed it since". So if somebody saves another text in the moment between, cruisectl finds it in GitHub's history afterwards and shows it to you. For the other fields it can't notice that.

## Move an issue

What a move changes depends on where your columns come from:

- **The field "Status" of a Project:** cruisectl changes only that field. GitHub can then close or open the issue too, if your Project has the workflow "Auto-close issue" or shares its statuses with the issues. If it shares them and you may not change the status of the issue, the card goes back by itself. `u` brings back only the field, so an issue that the workflow has closed stays closed.
- **The statuses that GitHub has for issues in some repos:** cruisectl changes the status. "Done" closes the issue, and another column opens it again. GitHub can't take a status away again, so nothing goes back to having none, also not with `u`. An issue that was closed as a duplicate can be opened here, but only GitHub's page can close it like that again.
- **Neither of them:** "Closed" closes the issue as completed, and "Open" opens it again.

An issue can be closed and still stand in any column but the last. Its card, its row in the backlog and its page then say `closed on GitHub`. Reopen it on GitHub if it isn't done.

## Order and sprints

They are those of your Project. Issues without a Project have neither.

- **Order:** a Project has one order for all its items, so a new place in a sprint can also change where the issue is in other views of the Project.
- **Sprints** are the iterations that aren't over. They are there once an issue is or was in one.
- **When an iteration ends,** GitHub leaves its open issues in it, and cruisectl shows them in the backlog. Closed ones stay in their sprint.
- **Many issues at once:** if GitHub is slow, cruisectl can stop before the last ones, and says which these are. It reads the whole Project before each change, so archive there what is done if that takes too long.

## Pull requests of an issue

A pull request belongs to the issue that it closes, as GitHub says. If it closes none, cruisectl looks at the names:

- A branch such as `issue-12-refunds` or `gh-12-refunds`, or a title with `#12` or `shop/web#12`, names its issue.
- A number alone, as in the branch `12-refunds`, and an issue that is only in the text are guesses, marked with `~`.

`:link` works as for [other stories](pull-requests.md#pull-requests-and-their-stories).

`p` sends a pull request to your team and moves its issue to where your team looks for reviews. If the pull request closes several issues, only the first one goes along, and the form names the others. An issue that can only be open or closed stays as it is. If GitHub has statuses for your issues, it often moves the issue by itself, and cruisectl then says that it is there already.

## Who wrote it

The Story tab says who wrote the issue, and whether GitHub counts them as part of the repo: as its owner, as a member of its organization or as a collaborator. It also names others who have changed its title or its text since. In a public repo, everybody can write one.
