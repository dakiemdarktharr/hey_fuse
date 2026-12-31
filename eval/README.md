# Measuring Fuse

```powershell
tools\dev.ps1 build eval\Fuse.Eval.csproj -c Release
$env:DOTNET_ROOT = "$PWD\.tools\dotnet"
$eval = 'eval\bin\Release\net10.0-windows10.0.19041.0\Fuse.Eval.exe'
& $eval offline                                   # no model calls
& $eval ask eval\results\<round>.jsonl 40         # at most 40 real calls, on the signed-in Claude plan; run again to continue, also after the usage limit; `poster-event*3` asks that case three times
& $eval score eval\results\<round>.jsonl details  # scores saved answers, as often as you like
```

Nothing here opens or edits a user's app. Plans are checked against the editor's own rules and a written document, never applied.

## What is in it
- `cases.json`: every question, how often it is asked, and what a right answer is. `routes.json`: sentences and the kind they should be routed to.
- `designs/`: pictures drawn from the HTML pages next to them (`render.ps1`, or `render.ps1 -Only clean-login` for one). `documents/`: what an editor would describe, in its own format.
- `results/`: raw answers, one JSON line per call.

## How it is scored
- **False flaws**: anything a review reports on a design drawn to be clean. Counted separately from major or critical ones.
- **Missed flaws**: a flaw the picture was drawn with is found when a reported flaw covers at least 30% of the smaller box and its words match the pattern in `cases.json`.
- **Plans**: accepted by `ActionSet.Check`, every target in the document, every needed change present, nothing beyond needed and allowed changes.
- **Guidance**: exactly one pointer, on the right control; no pointer once the goal is reached.
- **Times**: from sending the question, after a fresh process had two seconds to start, as when the user holds the keys.

## Rules
- `"set": "held"` is for checking a change, never for finding one. Its answers are not printed; only totals are.
- Do not change a case, a pattern or a threshold to raise a score. If a case is wrong, fix it, say so in the log, and score old and new answers again with the same rules.
- Compare rounds only with the same cases and number of runs, and keep a change only when it beats the spread of the baseline.
