# Sample pictures with known flaws

Drawn by `../SampleSet.cs`; `samples.json` lists, for each picture, the request to send and the flaws it was drawn with. `bounds` are x, y, w, h in the picture's pixels.

Scoring a review of one picture:
- A known flaw is found when a reported flaw describes the same problem and its bounds overlap the known ones. Matching the description needs a judge; overlap alone is not enough.
- Recall = known flaws found / known flaws. Count critical ones separately.
- `ui-clean.png` has no intended flaw: anything major or critical reported there is a false positive.
- Extra minor remarks elsewhere are not errors by themselves.

`measurable` marks what pixel measurement must find without a model (checked by the tests).

To redraw: set `FUSE_REGEN_SAMPLES=1` and run the module tests. Text rendering depends on the installed Segoe UI, so commit redrawn pictures only when the drawing changed.
