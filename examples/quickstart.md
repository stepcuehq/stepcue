# StepCue quickstart

Anything before the first step is for you, not the prompter.
Open this file in StepCue, then press Ctrl+Alt+Shift+→ to move through it.

## Welcome
TIME: 45s
SAY:
- This is a StepCue script: plain Markdown, one `##` heading per step
- You can see this window; your screen recorder can't
- Next step: **Ctrl + Alt + Shift + →**

## Show some code
SCENE: Code
TIME: 1m30s
SAY:
- Open the retry helper and explain why we only retry on throttling
- Point out the jitter: it stops every client retrying at the same moment
SHOW: src/gateway/retry.ts, lines 12–40
NOTE: Zoom VS Code to 150% before this step.

## Run it
SAY:
- Run the smoke test; it simulates an outage of the main model
RUN: npm run smoke
EXPECT:
```text
primary: throttled (simulated)
fallback: haiku  ok  1.2s
```

## Several commands
SAY:
- Press the copy hotkey once for the first command, again for the second
RUN:
```bash
$ docker compose up -d
$ npm run ingest
```
RUN: npm run dev
EXPECT: The app answers on http://localhost:3000
