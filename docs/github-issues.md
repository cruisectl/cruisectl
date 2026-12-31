# Issues on GitHub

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

For [templates of your own](stories.md#new-stories), the entry in `[[repos]]` needs `github = "shop/pay"` instead of `jira_projects`. An issue without a type gets the one for `issue`. `epic` does nothing for issues. The templates that a repo has for issues on GitHub's page aren't used.

What a move changes depends on where your columns come from:

- **The field "Status" of a Project:** cruisectl changes only that field. GitHub can then close or open the issue too, if your Project has the workflow "Auto-close issue" or shares its statuses with the issues. If it shares them and you may not change the status of the issue, the card goes back by itself. `u` brings back only the field, so an issue that the workflow has closed stays closed.
- **The statuses that GitHub has for issues in some repos:** the status. "Done" closes the issue, and another column opens it again. GitHub can't take a status away again, so nothing goes back to having none, also not with `u`. The same goes for an issue that was closed as a duplicate: you can open it here, but only GitHub's page can close it like that again.
- **Neither of them:** "Closed" closes the issue as completed, and "Open" opens it again.

The Story tab of an issue says who wrote it, and whether GitHub counts them as part of the repo: as its owner, as a member of its organization or as a collaborator. It also names others who have changed its title or its text since. In a public repo, everybody can write one.

An issue can be closed and still stand in any column but the last, for example in one of a Project. Its card, its row in the backlog and its page then say `closed on GitHub`, and the message after a move or `u` says it too. Reopen it on GitHub if it isn't done.

`p` also moves the issue of a pull request to where your team looks for reviews, as for stories of Jira. If GitHub has statuses for your issues, it often does that by itself once the pull request is no draft any more, and cruisectl then says that the issue is there already. If the pull request closes several issues, only the first one goes along, and the form names the others. An issue that can only be open or closed stays as it is.

**The order and the sprints** are those of your Project. Issues without a Project have neither. A Project has one order for all its items, so a new place in a sprint can also change where the issue is in other views of the Project. The sprints are the iterations that aren't over, and they are there once an issue is or was in one. When an iteration ends, GitHub leaves its open issues in it, and cruisectl shows them in the backlog. A closed issue stays in its sprint, because the backlog only has open ones. If you put many issues into a sprint at once and GitHub is slow, cruisectl can stop before the last ones, and says which these are. It reads the whole Project before each change, so archive there what is done if that takes too long.

A pull request belongs to the issue that it closes, as GitHub says. Otherwise a branch such as `issue-12-refunds` or `gh-12-refunds` names its issue, or a title with `#12` or `shop/web#12`. A number alone, as in the branch `12-refunds`, and an issue that is only in the text are guesses, marked with `~`. `:link` works as for [other stories](pull-requests.md#pull-requests-and-their-stories).
