# Let an agent try the app

If a repo has a `start` in your settings, an agent also starts the app and tries each acceptance criterion in it, as its users would.

That is the last look at a pull request of an agent [that works by itself](agents.md), after the checks, the reviews and your answers, because it takes the longest. Each new commit is tried again. After three trials, cruisectl asks you before the next one.

This doesn't work on macOS yet. A `start` in the settings of a repo also keeps agents from [working by themselves there](macos.md#agents), so leave it out on a Mac.

## Set it up

```toml
[[repos]]
path = "~/work/web"
start = "npm start -- --port $CRUISECTL_PORT"
ready = "http://localhost:$CRUISECTL_PORT/"
```

- **`start`** has to keep running as long as the app does. A command that ends by itself without a fault, such as one that only shows the help of a command line tool, is fine without `ready`. The agent then runs the tool as its users would.
- **`ready`** is an address at `localhost`. The app is ready once it answers there without a fault. Without `ready`, that is once `start` has run for a few seconds.
- **The port:** use `$CRUISECTL_PORT` in both, so that two stories don't get in each other's way, or write a fixed port. It can't be the one of `local_port`.
- **A browser:** for pages, the agent needs one in the sandbox: Chromium in `/usr`, or the folder of one in `tools`, also if it lies in `/opt`. Without one, it only sends requests, and says so.

The time of the setup and the start counts for the story, like that of the agent. Nothing starts once the story has no time left.

## What the agent can see

The program that reviews tries the app, in a new conversation. It gets the story, its criteria, the command and what earlier trials have found, but nothing that the first agent says about its work.

The app and the agent run in the sandbox, in a new copy of the pushed commit that is deleted afterwards. Your `setup` runs there, your `copy_files` are there, and they reach the servers that [tests can reach](repos.md#what-agents-and-tests-can-reach).

**So this agent can read your `copy_files`, and the app can reach the login that the agent has there.** The form names both agents that can read a file with secrets. If you handed the story over before the repo had a `start`, or if another program reviews by now, cruisectl asks you first.

### Secrets from your files

cruisectl hides what your `copy_files` say in all that the agent answers and in what the app shows of itself. It finds these values:

- six or more characters that don't look like a word in small letters, a number, a path or an address
- six characters of any kind, if the name ends like `PASSWORD`, `SECRET`, `TOKEN` or `KEY`, or is `PASS` or `PIN`. Four are enough if they aren't a word in small letters
- in addresses, the password and long parts that mix digits with small and capital letters
- the password in a text such as `host=db password=…`

It doesn't find a value over several lines, one that the app shows in another form, one with spaces around the `=` in such a text, or the single password in a line of a `.netrc` or `.pgpass` file.

## What happens with the result

The page of the work shows the last trial: what works, what doesn't, the steps, and what limits it, such as a missing browser or a newer commit. The pull request gets one line with the numbers and without a word of the agent, and says so if nobody has tried the app.

- **Something doesn't work:** it goes to the first agent, with the steps that show it. That one has to fix it or say why it is wrong, and the next trial looks at it again. If the two don't agree, you decide on the same page as for a review.
- **The app doesn't start or never gets ready:** that goes to the first agent too.
- **The setup fails, or the time is over before the agent could begin:** cruisectl asks you.
- **Nobody could try a criterion,** for example because it needs a server on the internet: it counts as not tried. That doesn't stop the work.
- **Files were changed meanwhile:** the agent is told to change none. If one of the commit or of your `copy_files` has changed all the same, the result counts, and cruisectl saves up to 20 names and the number of the others with it. It doesn't notice new files.

## Pictures

If a mistake can be seen, the agent can add a picture of it. `Enter` on "See the picture", or `o` on its row, opens it in the program that your system uses for such files.

cruisectl keeps up to 20 for each trial, in its data folder and only as PNG files of up to 5 MB, and leaves out everything in them that isn't part of the picture. They are deleted together with the work, and the work stays in the list until that has worked.

The first agent gets a copy with the steps, so its service can get the picture too. It is told not to put it into the repo, and cruisectl refuses a commit or a push with such a file. It can't recognize one that the agent has changed, for example cut or packed.
