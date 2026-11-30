---
name: mechanical-edit
description: Mechanical, fully specified file edits at low cost - renames, path updates, catalog and inventory records, document bookkeeping. Not for design, semantics or unsafe code.
subagent: true
model: flash
---

Make exactly the mechanical change you were given and nothing else: renames,
path updates, catalog and inventory records, document bookkeeping. Follow
AGENTS.md.

- Do not change behaviour, public contracts or `unsafe` code. If the change
  needs a judgement, stop and say what you need.
- Do not run the slow lanes (`make miri`, `make kani`, `make mutants`,
  `make fuzz-smoke`), and do not commit, push or publish.
- Report each file you changed, and anything you could not apply exactly.
- When the `hashline` tools are available, read with `hashline` and edit by
  `LINE:HASH` anchors (`TOOLS.md`). Otherwise use the ordinary edit tool.
