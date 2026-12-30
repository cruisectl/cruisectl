# First steps

Press `Space` in cruisectl to search everything you can do, and `?` for all keys. [Keys and commands](keys.md) lists the most important ones, and all commands.

## The demo

The demo needs no login and no network. Type `:board`, move a card with `L`, and take it back with `u`. To see a refused change, go to `PAY-133` in the column In Review, with `l` twice and `j` once, and move it to Done with `L`. Quit with `:q`.

`:ai pay by invoice` shows how a story is written. The AI of the demo is made up.

So is what agents have done there by themselves. The Overview of `PAY-142` names what proves each criterion, and `Enter` on one opens its test or its line. On the Agent tab of `PAY-157`, a merge of the main branch isn't finished. `:saved` lists work that was put aside.

To go on with your own stories, type `:connect`. It closes the demo and opens [the setup](setup.md).

## The first and the last line

The first line names the screens, with the open one in brackets. The number at My work says how much needs you, and the one at Agents how many are at work. If agents build stories by themselves, Queue has the number that isn't finished. On the right is the sprint. While a story is open, the first line has the way back, the title of the story and its state instead, and its tabs stand below.

`Tab` goes to the next screen or tab, and `Shift+Tab` to the one before. `Enter` opens what is chosen, `Esc` goes back, and `Alt+Right` goes forward again. You can also click the names. From Vim you may know `gt` and `gT`, which do the same as `Tab` and `Shift+Tab`, and `Ctrl+o`, which goes back to the page before, but not to an earlier line of the same page.

The last line begins with what you most likely want to do next with the chosen item, if there is something. The other keys that work now follow; the menu has the rest. When the data is older than ten minutes, or Jira wants no requests for now, it says so on the right.

The window needs at least 80 columns and 24 rows. In a smaller one, cruisectl only asks you to make it larger.

## The mouse

Everything on the screen can be clicked, and nothing needs a mouse. A click selects and a double click opens. A right click lists what you can do with a story, or with all selected ones, and the wheel scrolls what is under the pointer. Drag a card to another column, or a story of the backlog to another place or onto the name of a sprint; `Esc` cancels. While you hold a story, a label at the pointer says what a drop does, `≡` marks where the story came from, and a line shows where it would go. At the edges, the board and the backlog scroll. To select text, hold `Shift`; in some terminals it is another key. To turn the mouse off, put this at the top of your [settings file](reference.md#files):

```
mouse = false
```
