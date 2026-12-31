# First steps

How to try the demo and find your way around.

If you get lost, press `Space` to search everything you can do, or `?` for all keys. [Keys and commands](keys.md) lists the most important ones.

## Try the demo

The demo has made-up stories and needs no login and no network:

```
cruisectl --demo
```

1. Type `:board` and press `Enter`.
2. Move a card to the next column with `L`, and take it back with `u`.
3. See what happens when Jira refuses a change: go to `PAY-133` in the column In Review, with `l` twice and `j` once, and move it to Done with `L`.
4. Type `:ai pay by invoice` to see how an AI writes a story. The AI of the demo is made up.
5. Quit with `:q`.

Agents have already worked there, which is made up too:

- **`PAY-142`:** the Overview names what proves each criterion. `Enter` on one opens its test or its line.
- **`PAY-157`:** on the Agent tab, a merge of the main branch isn't finished.
- **`:saved`** lists work that was put aside.

To go on with your own stories, type `:connect`. It closes the demo and opens [the setup](setup.md).

## Find your way

| Key | Where it leads |
|---|---|
| `Tab`, `Shift+Tab` | To the next screen or tab, or the one before |
| `Enter` | Into what is chosen |
| `Esc` | Back |
| `Alt+Right` | Forward again |

You can also click the names. If you know Vim, `gt`, `gT` and `Ctrl+o` work as well.

**The first line** names the screens, with the open one in brackets, and shows the sprint on the right. The number at My work says how much needs you, the one at Agents how many are at work, and the one at Queue how many stories of agents aren't finished. While a story is open, the first line has the way back, its title and its state instead, and its tabs stand below.

**The last line** begins with what you most likely want to do next. The other keys that work now follow. When the data is older than ten minutes, or Jira wants no requests for now, it says so on the right.

The window needs at least 80 columns and 24 rows. In a smaller one, cruisectl only asks you to make it larger.

## The mouse

Everything on the screen can be clicked, and nothing needs a mouse.

| Mouse | What it does |
|---|---|
| Click | Selects |
| Double click | Opens |
| Right click | Lists what you can do with a story, or with all selected ones |
| Wheel | Scrolls what is under the pointer |
| Drag a card | Moves it to another column |
| Drag a story of the backlog | Moves it to another place, or onto the name of a sprint |

While you drag, a label says what a drop does, and `Esc` cancels.

To select text, hold `Shift`; in some terminals it is another key. To turn the mouse off, put this at the top of your [settings file](settings.md):

```
mouse = false
```
