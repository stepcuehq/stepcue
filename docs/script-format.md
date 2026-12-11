# StepCue script format

A StepCue script is a Markdown file. It stays readable on GitHub and in any editor.

## Structure

- `# Title`: the first level-1 heading names the script. Optional.
- Text before the first step is for people reading the file; the prompter does not show it.
- `## Step title`: every level-2 heading starts a step.

## Fields

A field starts with its name and a colon at the beginning of a line. Names are case-insensitive.
Everything after it, up to the next field or step, belongs to that field.

| Field | Shows | Notes |
|---|---|---|
| `SAY:` | Talking points | Bullets (`-`, `*`, `+`, `1.`) or short paragraphs. Keep them as prompts, not full sentences to read. |
| `SHOW:` | What to open or point at | File and lines, a URL, a panel. |
| `RUN:` | Commands to run | See below. Shown in amber; the copy hotkey copies them one at a time. |
| `EXPECT:` | What the output should look like | Text or a fenced code block. |
| `NOTE:` | Reminders for you | Text in a step before any field is a note too. |
| `SCENE:` | Nothing; switches OBS | The OBS scene to switch to when the step starts (needs the OBS option on). |
| `TIME:` | A target next to the step timer | `90`, `90s`, `2m`, `1m30s`, `1h5m` or `2:30`. The timer turns red when you run over. |

A field can appear more than once in a step; its contents are combined in order.

### Commands

There are three ways to write them:

- **Inline:** `RUN: npm test` is one command.
- **One per line:** under `RUN:`, each line is a command. List markers, a leading `$ ` prompt and wrapping
  backticks are removed.
- **Fenced block:** a fenced block under `RUN:` is one command and keeps its line breaks. A leading `$ ` is
  removed from each line.

~~~markdown
RUN: npm test
RUN:
- `git checkout ch03-step2`
$ npm test
RUN:
```bash
$ docker compose up -d
$ npm run ingest
```
~~~

The first press of the copy hotkey copies the first command of the step, the next press the second, and so on.

## Formatting inside fields

`inline code` and **bold** are rendered. Fenced code blocks keep their line breaks. Other Markdown is shown as
plain text.

## Errors

- A code block that is never closed stops the script from loading; StepCue shows the line where it starts and
  keeps showing the last good version while you fix it.
- An unreadable `TIME:` value is a warning; the step still loads.

## Using the parser elsewhere

The format is implemented by the `stepcue-script` Rust crate in this repository (`crates/stepcue-script`), so
other tools can read the same files: `stepcue_script::parse(&text)` returns the title, the steps and warnings.
