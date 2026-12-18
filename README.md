# work_tracker ⏱

A tiny terminal stopwatch for contract work. Time segments go into SQLite and come back out as an invoice CSV.

```
┌ tasks · abcd ────────────┐┌ detail ──────────────────────────────────────────┐
│● lw-2                    ││00:00:04  running                                 │
│  lw-10                   ││                                                  │
│  lw-5                    ││comment: lw-2                                     │
│  lw-1                    ││client:  abcd ($999/hr)                           │
│                          ││total:   02:30:04  (150 min, $2497.50)            │
│                          ││                                                  │
│                          ││segments:                                         │
│                          ││  #49    2026-12-17 21:02  running                │
│                          ││  #9     2026-12-17 12:00  150 min                │
└──────────────────────────┘└──────────────────────────────────────────────────┘
 ● lw-2 00:00:04 │  │ g/j/k/G o i space d q
```

## Install

```sh
cargo install --path .
```

## Keys

| key     | does                                                  |
|---------|-------------------------------------------------------|
| `j`/`k` | move                                                  |
| `g`/`G` | jump to top / bottom                                  |
| `o`     | new task (comment, then client)                       |
| `i`     | new segment for the hovered comment                   |
| `space` | pause / resume                                        |
| `d`     | delete the hovered comment's segments (asks first)    |
| `q`     | quit (ends the running segment)                       |

Only one segment can run at a time. Pause before starting another.

## CLI

```
Usage: wt [COMMAND]

Commands:
  tui     Open the TUI (default when no subcommand is given)
  csv     Print the invoice CSV to stdout
  list    List tasks (filters are ANDed)
  edit    Edit a task with a JSON patch
  rm      Remove a task by id
  client  Manage clients
```

```sh
wt client add acme 100                    # name, $/hr
wt tui  -c acme -m 2026-12                # filter by client / month
wt csv  -c acme -m 2026-12 > dec.csv
wt list -c acme -k lw-5                   # -i <id> also works
wt edit 12 '{"minutes": 45, "start": "2026-12-10 14:05"}'
wt rm 12
```

`edit` keys: `client`, `comment`, `start` (local `YYYY-MM-DD HH:MM`), `minutes`.

## Files

| what   | where                                                   |
|--------|---------------------------------------------------------|
| data   | `$XDG_DATA_HOME/work_tracker/tracker.db` (`~/.local/share/...`) |
| config | `$XDG_CONFIG_HOME/work_tracker/config.toml` (`~/.config/...`)   |

```toml
# optional; defaults to `date +%z`
utc_offset_minutes = -300
```
