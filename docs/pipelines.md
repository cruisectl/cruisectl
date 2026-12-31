# Pipelines

![The runs of the demo, those that need you first](../assets/pipelines.png)

`:pipelines` lists runs of GitHub Actions. `/@lena` shows those of the pull requests of one person, and `/@me` those of yours. Words can name the repo, the workflow and the branch, such as `/api deploy main`. `is:failed`, `is:waiting`, `is:running` and `is:passed` show the runs in that state, and several of them show all that fit one. Cancelled runs and those that passed before today aren't in the list.

The Checks tab says what started each run, for example `push`, `pull request`, `by hand` or `by schedule`. `:pipelines` says so in the details of a run, and in the list if two rows would look the same without it. A running job names the step it is at.

On a run, `r` runs the failed jobs, all of them or a single one again, on the same commit as before, and `x` cancels it. `:run` starts a workflow and asks for what it needs.

On a run that waits for an approval, `a` approves and `x` rejects it. You see the run and its attempt, the commit, who started it and who may approve, and to approve you type the name of the environment. For environments in the setting `quick_environments`, a yes is enough.

Before you answer, you see what is new for the environment: the commits since the last deployment to it that worked, and a warning if commits that are there now would be gone, if a later deployment failed or still runs, or if GitHub calls the last one inactive. `PgDn` shows more commits. If GitHub doesn't tell, it says so. The Checks tab shows the same.

On a failed run in the Checks tab, `Enter` shows why it failed, with the lines of the log around the message. `Enter` again shows the whole log of the step, where `/` searches. Of a run that isn't over yet, you see the steps that are done. On a run that has begun and didn't fail, `Enter` lists its jobs, and `Enter` on a job shows its log. On these pages, and on those of a proof, of saved work and of a merge that waits, the same keys move and search as everywhere, and `Space`, `:`, `?` and `g` with a letter work too. Keys for the story behind the page say that you have to close it first, with `Esc`.

If cruisectl finds the names of the failed tests in the log, it also says in which other runs the same tests failed. It compares only with runs whose failure it has read since the engine started, so "in none of them" doesn't mean that a test never failed before.
