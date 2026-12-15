# Terminal output

How the terminal output is coloured and sized. Files the tool writes (backup and snapshot
JSON, the `docs -o` markdown) never contain escape codes and are not described here.

## Flags and environment

| Control | Effect |
| --- | --- |
| `--color auto` (default) | Colour only when stdout (stderr for errors) is a terminal |
| `--color always` | Always colour, also when piped |
| `--color never` | Never colour; an explicit flag beats the environment |
| `NO_COLOR=1` | Turns colour off in `auto` mode |
| `CLICOLOR_FORCE=1` | Turns colour on in `auto` mode, also when piped |
| `COLUMNS=N` | Width for tables and the `layout` grid, checked first |
| terminal size | Used when `COLUMNS` is not set and stdout is a terminal |
| no terminal, no `COLUMNS` | Unlimited width (one grid group per keyboard half) |

`--color never` and piped output are plain text with the same words as the coloured
output; colour never changes the words. The one coloured-only line is the `layout` legend.

### Width

`ui::table_width()` is the single source of width. It takes `COLUMNS` if that is a
positive number, else the terminal size (comfy-table's own probe, which reads the size of
the terminal on stdout and needs stdout to be a TTY), else no limit. Every comfy-table
table is given this width and wraps long cells to fit. The `layout` grid is drawn by the
tool itself with the same width: a half that is wider than the terminal is split into
column groups (`col 0`-`col 4`, then `col 5`-`col 7`, ...) that each fit, and a wide key is
never cut between groups. A single cell wider than the width cannot be wrapped (for
example a very long path after `From:`).

## Palette

Only the 16 ANSI colours and text effects are used, never RGB or 256-colour codes, so the
terminal theme decides the actual shades. The palette lives in `src/ui.rs`
(`Category::style`); every command goes through it.

### Keycode categories

A decoded keycode name is coloured by its category wherever it appears: `find`, `get`,
`set` preview, `verify` and `restore --dry-run` tables, `encoder get`, `macro get`,
and `layout`.

| Category | Colour | Keycodes |
| --- | --- | --- |
| letter | cyan | `KC_A` ... `KC_Z` |
| digit | blue | `KC_0` ... `KC_9` |
| punctuation | magenta | minus, equal, brackets, backslash, semicolon, quote, grave, comma, dot, slash |
| modifier | yellow | left/right ctrl, shift, alt, gui; `MT(...)` |
| navigation | green | arrows, home, end, page up/down, insert, delete |
| function | bright magenta | `KC_F1` ... `KC_F24` |
| editing | bright cyan | enter, esc, tab, space, backspace, caps lock |
| media | bright green | mute, volume, media transport, brightness, mission control, launchpad |
| mouse | white | ZMK `MB1`, `MB2` |
| layer/macro | bold bright yellow | `LT(...)`, `MO(...)`, `MACRO(n)` |
| rgb | bright blue | `RGB_TOG` ... `RGB_SPD` |
| system | bright red | print screen, scroll lock, pause, num lock, application, sysreq, Keychron custom range |
| none/transparent | dim | `KC_NO`, `KC_TRANSPARENT` |
| unknown | bold red, underlined | anything that did not decode |

### Other items

| Item | Style |
| --- | --- |
| physical key names (`esc`, `space_left`) | bold |
| matrix coordinates (`R2 C3`, `2,3`) | dim |
| layer 0 and 1 | dim |
| layer 2 (primary) | bold green |
| layer 3 (fn) | bold yellow |
| decimal value | plain |
| hex value (`0x0029`) | dim |
| section headings (`=== LEFT HALF ===`) | bold, underlined |
| table headers | bold bright white |
| labels in `Label: value` blocks | bold |
| counts in summaries | bold |
| file paths | underlined |
| `Device:` line | label bold, role in parentheses bold cyan |
| `OK` | bold green |
| `FAILED`, `error:` | bold red |
| `WARNING:` | bold yellow, text yellow |
| `*` marker in `scan` | bold green |
| `--yes`, `--dry-run` hints | bold yellow |
| differing board value / backup value in diff tables | `(value)` in red / green, name in category colour |

## `layout`

```text
keychron-ultra8k layout                       # coloured by the role of each physical key
keychron-ultra8k layout --from FILE           # coloured by the bindings in a backup or snapshot
keychron-ultra8k layout --live                # the same, read from the board (read-only)
keychron-ultra8k layout --from FILE --layer 3 # another layer (default: the primary layer)
```

Without a keymap each cell holds the physical key name and its matrix coordinates, in the
category colour of the key's usual binding (knobs: media, `m1`-`m5`: layer/macro, `f1`-`f12`:
function, and so on). With a keymap each cell has three lines: the binding (without the
`KC_` prefix, cut at 12 characters), the physical key name, and the coordinates. A wide key
(`shift_left`, `space_left`, ...) is one cell spanning its matrix columns and shows
`4,1-2`; gaps and unused cells are dim `gap` and `-`.

A legend of the category colours is printed above the grid, only when colour is on.

## Checking by eye

The automated tests cover escape codes, stripped text, widths and the classification of
every keycode in the board definition. What they cannot judge is how the 16 colours look
in a particular terminal theme (for instance bright white table headers on a light
background, or `white` mouse keys against the background) and whether neighbouring
categories are easy to tell apart. Look at `layout --from tests/fixtures/example-backup.json`
in your terminal; to try a narrow terminal run it under `COLUMNS=60`.
