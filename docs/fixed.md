# Fixed

Patched:
- CJK/plain-text link scanning now no longer misses valid matches in continuous text.
- Existing wiki links and nested link fragments are now filtered out so the plugin does not insert a new link inside an existing one.
- Default scanned link selection now prefers the alias/text that exactly matches the page text, instead of falling back to the first option.
- Link generation now compares against the target note title when deciding whether alias text is needed, so exact title matches produce `[[Title]]` and alias matches produce `[[Title|Alias]]`.

For broader follow-up ideas, see [matching-mechanism-upgrade.md](A:/Piece/Documents/Coding/obsidian-note-linker/docs/matching-mechanism-upgrade.md).