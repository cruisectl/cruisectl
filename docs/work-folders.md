# Work folders

What happens with the folders in which agents work: when they go away, and how to get work back.

## Finished work folders

A week after the pull request of a branch was merged, its work folder goes to the trash by itself. There it stays for at least two weeks. `:saved` [lists it](#saved-work), and `r` puts it back. Then it stays for at least another week.

cruisectl looks for such folders when the engine starts, and then once a day while it runs.

### When a folder stays

It stays where it is, and cruisectl looks again the next day, if:

- it has changes that aren't committed, new files, a stash, or files that Git ignores
- it has commits that weren't in the pull request, also on another branch, or that GitHub doesn't have
- a merge in it is only half done, or an undo has kept something of yours
- a setup has undone changes there and you haven't been told yet, or it was cut off
- an agent, a terminal or another program still works in it
- anything in it has changed in the last week, you have used Git there, or an agent or a shell of cruisectl was in it
- the branch has another pull request that is open or was closed without a merge later
- cruisectl can't find all of this out, for example without a connection

**What the setup has made,** such as `node_modules`, doesn't keep it there as long as nothing in it has changed since, and neither do files from `copy_files` that nobody has changed. If anything has come into such a folder later, for example a local database or a cache, the work folder stays.

These stay until you delete them yourself:

- folders with files that Git ignores, which a build or a program often leaves
- the folder of a pull request that was only closed
- a folder that couldn't be cleaned up within two weeks after the merge, for example because cruisectl didn't run. After that, cruisectl no longer knows the pull request.

## Saved work

`:saved` lists what cruisectl has put aside, so that no work gets lost:

- **Work folders** that made room for a new one, for example because you dropped a story and handed it over again, and [finished ones](#finished-work-folders). They stay for at least two weeks. After that, cruisectl deletes them when the engine starts, unless something in them was changed since.
- **Commits of an agent**, which it has in a copy of the repo of its own, when a new agent began without them. They stay while they are nowhere else.
- **What an agent left** when you moved or deleted its work folder yourself. cruisectl never deletes that by itself.

If a repo isn't in your settings any more, nothing of it is deleted by itself.

### Look into it

Below the list you see where the folder is, and what in the one under the cursor is nowhere else: commits, changed and new files, and files that Git ignores. For that, cruisectl compares with what it last loaded from GitHub, and it doesn't ask GitHub again. It also names what it didn't look into, such as another repo inside of the folder. A story stands in front if cruisectl knows it from its own work or from the name of the branch.

At the top stands what cruisectl could not read, with the reason. There may be work in it too.

`Enter` shows each commit and each file by its name, up to 200 of a kind. It says how many more there are. `/` searches these names, but not those that aren't listed.

### Put it back

`r` puts back what is under the cursor, after a question:

- **A work folder** goes back to its place, unless there is another one by now. If an agent has committed something in it, the next agent there takes that over.
- **Commits of an agent** go back to it, and what it has committed since then is put aside for them. If an agent works by itself there later, it takes over these commits too.
- **What an agent left,** or the commits of an agent whose work folder is gone, come into a new work folder, and stay in this list too. They are on no branch there: `git log --glob=refs/agent/kept` shows them.

### Delete it

`x` deletes it for good. Before that, cruisectl looks at it once more, also on GitHub, and names what would be lost: the first five of each kind and how many more there are. Only then you can choose `Delete`. If that changes before you do, in it or on GitHub, cruisectl deletes nothing and asks again.

### Get a single file or commit

To get a file back from a work folder, copy it out of the folder that is named there. For a commit of your own, use Git in that folder.

Don't do either with commits of an agent, and run no Git command inside of the agent's own Git folder, which is `.git/agent.git` in a work folder: the agent could write its settings, and Git starts programs that they name. Put them back with `r` instead, or [get them from the work folder of the story](agent-in-a-terminal.md#commits-from-before).
