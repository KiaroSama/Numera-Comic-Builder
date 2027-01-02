---
description: Use the installed text-edit command to replace one region, then compose from its existing artwork.
---

Use the installed text-edit command to replace one region, then compose from its existing artwork. Follow the canonical `numera-comic-builder` skill. Substitute the actual book paths, identifiers and text.

```text
bin/numera-comic-builder --project BOOK text set --manifest pages.json --page p001 --region r001 --text "The light is fading."
```

For any translated text, before drafting or reviewing, open `skills/numera-comic-builder/references/voice/index.md` from the package root. Follow its mandatory writing and translation workflow, load all four packaged writing skills and compare the final wording with its source.
