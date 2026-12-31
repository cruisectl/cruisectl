# Notifications

When you hear from cruisectl, and how to choose what you want to hear of.

## What you hear of

cruisectl sends a notification to your desktop, even while no window of it is open:

- **An agent needs you:** it asks something, is done with its turn, has finished, failed or stalled, or has stopped at a usage limit. Its story is then in **Needs you**. Nothing is sent about an agent that you are typing to.
- **Somebody asks you for a review.** If they only ask a team that you are in, nothing is sent.
- **A colleague answers on your pull request:** they comment, want changes, or have approved it and nobody else has to answer. Comments of an AI or a bot don't count.
- **A pipeline fails,** on one of your open pull requests or on the default branch of a repo in your settings.

While an agent works on the story, it takes care of its pipelines and of the changes that colleagues want, so nothing is sent about these.

It only names the story and says why, such as "PAY-1: claude asks you" or "PAY-1: a colleague commented". Without a story, you see the repo, such as "pay#88" for a pull request or "pay" for a pipeline on the default branch.

### In the window

Every open window of cruisectl shows the same at the bottom. Press `gm` or click the message to open the agent, the story, the pull request or the pipelines. `gm` still works when the message is gone. While you type in a program or in a form, leave it first.

The message goes once you have read it, or once nobody waits for you there any more. A window doesn't tell you what you have open in it already.

## What your computer needs

- **On Linux,** the program `notify-send`, which is in the package `libnotify-bin` or `libnotify` on most systems, and an engine that was started from your desktop. Without them, you see the news only in the windows of cruisectl.
- **On macOS,** you may have to [allow them](macos.md#notifications) first.

## Mute them

For a meeting, press `Q` or type `:mute`. Then you get no notifications, no sounds and no news at the bottom of a window, until you press `Q` again or click `muted` at the top, also after a restart.

What happens during that time or in [quiet hours](#choose-what-you-want) isn't sent afterwards, but the lists in cruisectl show it.

## Choose what you want

This table is in your [settings file](settings.md). What you leave out stays on, apart from `sounds` and `quiet`. Like every `[table]`, it has to come after the settings that belong to none, such as `mouse`:

```toml
[notifications]
needs_me = true       # An agent asks, is done with its turn, has stalled or is at its limit
finished = true       # An agent has finished
failed = true         # An agent failed
reviews = true        # A review is wanted, or your pull request got a yes or a wish for changes
comments = false      # A colleague commented on your pull request
pipelines = false     # A pipeline failed
sounds = true         # You also hear them
quiet = "22:00-07:00" # No notifications and sounds during these hours, every day
```

What a colleague writes together with a yes or a wish for changes belongs to `reviews`, not to `comments`.

To turn everything off, put this at the top of the file instead of the table:

```toml
notifications = false
```

### Sounds

There is one sound for what needs you, which includes reviews and comments, one for an agent that has finished, and one for what failed, which includes pipelines. When several notifications come at the same moment, you hear only the most urgent one.

To choose them, use a table of their own in place of `sounds = true`, with a file of your own or `false` for none. What you leave out has the usual sound:

```toml
[notifications.sounds]
needs_me = "~/sounds/hello.oga"
finished = false
```

- **On Linux,** this needs `paplay`, which is in the package `pulseaudio-utils` or `libpulse` on most systems, or `pw-play` of PipeWire. If you have neither, you hear nothing, also not the sound that your desktop may have for notifications.
- **Files** such as `.wav`, `.oga` and `.flac` work there, and [others](macos.md#notifications) on macOS. A sound ends after five seconds. If your file can't be played, you hear the usual sound.
- **"Do not disturb" of your desktop** doesn't stop them, because cruisectl plays them itself.
- **Over SSH** you don't hear them. They come from the computer that the engine runs on.

## When they come

- cruisectl reads GitHub every 20 seconds while a window of it is open, and every 2 minutes otherwise, so news from there takes that long.
- What happened before the engine started isn't sent, and neither is what happened before cruisectl read a repo for the first time.
- The same news about the same agent or pull request comes at most every two minutes.
- All pipelines that fail for one commit are one notification. A default branch that stays red is told once, until the workflow passes again.
- When more than three things happen at once, or while your desktop is slow to show notifications, they become one, such as "4 agents need you" or "5 things need you".
