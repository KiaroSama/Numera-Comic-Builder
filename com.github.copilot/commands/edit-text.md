---
description: Use the installed text-edit command to replace one region, then compose from its existing artwork.
---

Use the installed text-edit command to replace one region, then compose from its existing artwork. Follow the canonical `numera-comic-builder` skill. Substitute the actual book paths, identifiers and text.

```text
bin/numera-comic-builder --project BOOK text set --manifest pages.json --page p001 --region r001 --text "The light is fading."
```
