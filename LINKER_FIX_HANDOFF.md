# Obsidian Note Linker: Auto-Link Bug Fix Handoff

**Date:** 2026-08-03  
**Issue:** Two related bugs in the auto-link matcher:
1. **Missed links:** Plain-text note titles are not recognized, especially CJK text like `林予晴` in `Writing/HSNU2005/07 第七章.md`
2. **Double-recognition:** Text already inside wiki-link syntax `[[...]]` or `[[Target|Alias]]` is re-linked, creating nested malformed links like `[[[[林|予晴]]]]`

**Root Causes**
- **Ignore-range construction** relies on Obsidian's metadata cache (`cache.links`) to skip existing wiki links. When links are malformed or nested beyond cache parsing, they escape masking.
- **Regex-based link masking** is too permissive (markdown links, frontmatter) and can leave gaps, especially around CJK boundaries where byte-length calculations diverge from character counts.
- **WASM matcher** uses ASCII-centric word-boundary logic that undershoots contiguous CJK sequences; fuzzy matching and alias expansion don't compensate for all script families.

**Scope**
- Fix the JS-side ignore-range construction to mask wiki links directly from text, not only from cache.
- Normalize overlapping/adjacent ignore ranges to prevent gaps.
- Add a JS-side supplemental fallback matcher for titles/aliases the WASM pass misses, especially CJK.
- Keep WASM as primary matcher; fallback is restricted to script-sensitive candidates.
- Do not refactor UI, replacement flow, or modal logic.

---

## Part 1: Identify Source File Locations

The bundled plugin is built from a TypeScript project. Based on the bundled structure, expected source layout:
```
src/
  ts/
    webWorkers/
      WasmWorker.ts          (wrapper around WASM exports)
    components/
      MatcherComponent.tsx   (orchestration, JsNote loading, scan pipeline)
      MatchSelectionComponent.tsx
    utils/
      IgnoreRangeBuilder.ts  (ignore-range construction - PRIMARY TARGET)
      JsNote.ts              (note parsing, frontmatter aliases)
    types/
      Note.ts                (Note class, aliases, ignore array)
      Range.ts               (IgnoreRange, boundary tracking)
```

**Action:** Search your workspace for `IgnoreRangeBuilder`, `IgnoreRange.getIgnoreRangesFromCache`, `JsNote.fromFile`, and `addInternalLinks`. These are the control points.

---

## Part 2: Fix Ignore-Range Construction

### 2.1 Replace Cache-Only Wiki-Link Masking with Text-Based Scanner

**Current behavior** (bundled code, line ~35351):
```typescript
addInternalLinks() {
    return this.addCacheItem(this._cache.links);
}
```

**Problem:** Relies only on `cache.links`. If Obsidian metadata parsing fails or the link is malformed (e.g., nested or has syntax errors), it's not in the cache, so it won't be masked.

**Fix:** Add a direct text-based wiki-link scanner that masks `[[...]]` spans regardless of cache state.

```typescript
addInternalLinks() {
    // First, try to mask from cache as before (fallback for well-formed links)
    this.addCacheItem(this._cache.links);
    
    // Second, scan text directly for wiki-link syntax [[...]] and [[...|...]]
    // This catches malformed, nested, or cache-escaped links
    this.maskWikiLinksFromText();
    
    return this;
}

private maskWikiLinksFromText() {
    // Match patterns: [[text]] or [[target|alias]] or [[#anchor|alias]]
    // Use a simple state machine or regex that handles nesting gracefully
    const wikiLinkRegex = /\[\[([^\[\]]*)\]\]/g;
    
    this._content = this._content.replace(wikiLinkRegex, (match, ...args) => {
        const start = args[args.length - 2];
        const end = start + match.length;
        this._ignoreRanges.push(new IgnoreRange(start, end));
        // Replace with spaces to preserve position offsets
        return " ".repeat(match.length);
    });
}
```

**Why this works:**
- Catches wiki links by direct text pattern, not metadata cache.
- Handles nested/malformed links that Obsidian stopped parsing.
- Preserves offset alignment by replacing with spaces.

---

### 2.2 Merge Overlapping and Adjacent Ignore Ranges

**Current behavior** (bundled code, line ~35322):
```typescript
build() {
    return this._ignoreRanges.sort((a, b) => a.start - b.start);
}
```

**Problem:** Only sorts; doesn't merge. Cache-derived and regex-derived ranges can overlap or leave tiny gaps, causing WASM to see partial matches.

**Fix:** Merge adjacent/overlapping ranges after sorting.

```typescript
build() {
    // Sort by start position
    this._ignoreRanges.sort((a, b) => a.start - b.start);
    
    // Merge overlapping and adjacent ranges
    const merged: IgnoreRange[] = [];
    for (const range of this._ignoreRanges) {
        if (merged.length === 0) {
            merged.push(range);
        } else {
            const last = merged[merged.length - 1];
            // If this range overlaps or is adjacent to the last one, merge them
            if (range.start <= last.end) {
                last.end = Math.max(last.end, range.end);
            } else {
                merged.push(range);
            }
        }
    }
    
    return merged;
}
```

**Note:** If `IgnoreRange` extends `Range` and `end` is a getter, you may need a helper method to update the end value. Adjust accordingly.

---

### 2.3 Tighten Regex-Based Ignore Helpers

**Current patterns** (bundled code, line ~35366):
```typescript
addMdLinks() {
    // Matches markdown links: [text](url)
    const regex = /\[([^\[]+)\](\(.*\))/g;
    return this.addIgnoreRangesWithRegex(regex);
}

addMdMetadata() {
    // Matches YAML frontmatter: ---...---
    const regex = /---(.|\n)*---/g;
    return this.addIgnoreRangesWithRegex(regex);
}
```

**Problems:**
- Markdown link regex can match across line boundaries unintentionally.
- Frontmatter regex is greedy and can overmatch if there are multiple `---` blocks.

**Fix:** Make patterns non-greedy and line-safe.

```typescript
addMdLinks() {
    // Non-greedy, avoid matching across multiple lines if possible
    const regex = /\[([^\[\]]+)\]\([^\)]*\)/g;
    return this.addIgnoreRangesWithRegex(regex);
}

addMdMetadata() {
    // Match only the opening frontmatter block (YAML convention: --- at start of file)
    // Use a more precise pattern: start-of-string, ---, anything, ---
    const regex = /^---\n([\s\S]*?)\n---\n/m;
    return this.addIgnoreRangesWithRegex(regex);
}
```

---

### 2.4 Order of Operations in `getIgnoreRangesFromCache`

**Current flow** (bundled code, line ~35401):
```typescript
static getIgnoreRangesFromCache(content, cache, name) {
    const ignoreRanges = new IgnoreRangeBuilder(content, cache, name)
        .addInternalLinks()
        .addHeadings()
        .addCodeSections()
        .addMdMetadata()
        .addHtml()
        .addMdLinks()
        .addWebLinks()
        .build();
    return ignoreRanges;
}
```

**Recommended order:**
1. Wiki links first (highest priority, catches all link syntax)
2. Code sections (prevent false matches inside code)
3. HTML tags (can contain text that looks like titles)
4. Frontmatter/metadata (YAML can have link-like patterns)
5. Markdown links
6. Web links
7. Headings (lowest priority, as they're typically not confused with plain text)

```typescript
static getIgnoreRangesFromCache(content, cache, name) {
    const ignoreRanges = new IgnoreRangeBuilder(content, cache, name)
        .addInternalLinks()      // Text-based wiki-link scanner (NEW)
        .addCodeSections()
        .addHtml()
        .addMdMetadata()
        .addMdLinks()            // Tightened regex (UPDATED)
        .addWebLinks()
        .addHeadings()
        .build();                 // Now includes merge logic (UPDATED)
    return ignoreRanges;
}
```

---

## Part 3: Add JS-Side Fallback Matcher for CJK Misses

The WASM matcher is primary. However, contiguous CJK sequences often fail because the matcher uses ASCII word-boundary heuristics (`\b`). Add a supplemental pass that catches titles/aliases the WASM scan didn't find.

### 3.1 Integrate Fallback After Worker Results

**Location:** In `MatcherComponent` or the result aggregation (bundled code, line ~35818).

**Current flow:**
```typescript
const noteStrings = jsNotes.map((jsNote) => jsNote.toJSON());
// ... send to WASM worker ...
return wasmWorkerInstance.findInVault(noteStrings, proxy(onLinkMatchingProgress));
```

**After worker returns:**
```typescript
const wasmResults = await wasmWorkerInstance.findInVault(noteStrings, proxy(onLinkMatchingProgress));

// Supplement WASM results with fallback matches for CJK and script-sensitive candidates
const allResults = supplementFallbackMatches(wasmResults, jsNotes);

return allResults;
```

### 3.2 Implement `supplementFallbackMatches`

```typescript
function supplementFallbackMatches(wasmResults, jsNotes) {
    // Build a map of note path -> result for quick lookup
    const resultMap = new Map(wasmResults.map(r => [r.note.path, r]));
    
    // For each note, check if any titles/aliases were missed by WASM
    for (const jsNote of jsNotes) {
        const result = resultMap.get(jsNote.path);
        if (!result) continue;
        
        // Build set of positions already matched by WASM
        const matchedRanges = new Set(
            result.linkMatches.map(m => `${m.position.start}-${m.position.end}`)
        );
        
        // Scan for missed title and alias candidates
        const fallbackMatches = findFallbackCandidates(
            jsNote.content,
            jsNote.title,
            jsNote.aliases || [],
            jsNotes,  // all notes for target candidates
            jsNote.ignore || [],  // ignore ranges
            matchedRanges
        );
        
        // Add fallback matches to result
        if (fallbackMatches.length > 0) {
            result.linkMatches = result.linkMatches.concat(fallbackMatches);
        }
    }
    
    return wasmResults;
}
```

### 3.3 Implement `findFallbackCandidates`

```typescript
function findFallbackCandidates(
    content: string,
    activeNoteTitle: string,
    activeAliases: string[],
    allNotes,
    ignoreRanges,
    alreadyMatchedRanges: Set<string>
) {
    const fallbackMatches = [];
    
    // Only look for titles/aliases that contain CJK or other script families
    // (where WASM word-boundary matching is likely to fail)
    const candidatesToCheck = allNotes
        .filter(note => isCJKOrScriptSensitive(note.title) || 
                       (note.aliases && note.aliases.some(a => isCJKOrScriptSensitive(a))))
        .filter(note => note.title !== activeNoteTitle); // Don't self-link
    
    // For each candidate, scan active note content for exact matches
    for (const candidateNote of candidatesToCheck) {
        const titleMatches = findExactMatches(
            content,
            candidateNote.title,
            ignoreRanges,
            alreadyMatchedRanges
        );
        
        for (const match of titleMatches) {
            // Create a LinkMatch-like object
            const linkMatch = {
                position: { start: match.start, end: match.end },
                matchedText: candidateNote.title,
                linkTargetCandidates: [
                    {
                        path: candidateNote.path,
                        title: candidateNote.title,
                        replacementCandidates: [
                            { content: candidateNote.title, isPreferred: true }
                        ]
                    }
                ]
            };
            fallbackMatches.push(linkMatch);
            
            // Mark as matched so we don't propose it again
            alreadyMatchedRanges.add(`${match.start}-${match.end}`);
        }
        
        // Also check aliases
        for (const alias of candidateNote.aliases || []) {
            if (isCJKOrScriptSensitive(alias)) {
                const aliasMatches = findExactMatches(
                    content,
                    alias,
                    ignoreRanges,
                    alreadyMatchedRanges
                );
                
                for (const match of aliasMatches) {
                    const linkMatch = {
                        position: { start: match.start, end: match.end },
                        matchedText: alias,
                        linkTargetCandidates: [
                            {
                                path: candidateNote.path,
                                title: candidateNote.title,
                                replacementCandidates: [
                                    { content: alias, isPreferred: true },
                                    { content: candidateNote.title, isPreferred: false }
                                ]
                            }
                        ]
                    };
                    fallbackMatches.push(linkMatch);
                    alreadyMatchedRanges.add(`${match.start}-${match.end}`);
                }
            }
        }
    }
    
    return fallbackMatches;
}

function isCJKOrScriptSensitive(text: string): boolean {
    // Return true if text contains CJK, Thai, Arabic, or other scripts
    // where ASCII word-boundary logic fails
    const cjkRange = /[\u4E00-\u9FFF\u3040-\u309F\uAC00-\uD7AF\u0E00-\u0E7F\u0600-\u06FF]/g;
    return cjkRange.test(text);
}

function findExactMatches(
    content: string,
    searchTerm: string,
    ignoreRanges,
    alreadyMatched: Set<string>
): Array<{ start: number; end: number }> {
    const matches = [];
    
    if (!searchTerm || searchTerm.length === 0) return matches;
    
    // Simple substring search
    let index = 0;
    while ((index = content.indexOf(searchTerm, index)) !== -1) {
        const end = index + searchTerm.length;
        const rangeKey = `${index}-${end}`;
        
        // Skip if already matched by WASM
        if (alreadyMatched.has(rangeKey)) {
            index++;
            continue;
        }
        
        // Skip if inside an ignore range
        if (isInsideIgnoreRange(index, end, ignoreRanges)) {
            index++;
            continue;
        }
        
        matches.push({ start: index, end });
        index++;
    }
    
    return matches;
}

function isInsideIgnoreRange(
    start: number,
    end: number,
    ignoreRanges: Array<{ start: number; end: number }>
): boolean {
    for (const range of ignoreRanges) {
        if (start >= range.start && end <= range.end) {
            return true;
        }
        // Also check for overlap (stricter boundary)
        if (!(end <= range.start || start >= range.end)) {
            return true;
        }
    }
    return false;
}
```

---

## Part 4: Test Cases and Verification

### Test File: `Writing/HSNU2005/07 第七章.md`

**Test Case 1: Missed Plain-Text Match**
- **Input:** Line with plain `林予晴` (not inside `[[...]]`)
- **Expected:** Auto-link matcher proposes `林予晴` as a link to the character note
- **Before fix:** No match offered
- **After fix:** Match offered, user can accept or reject

**Test Case 2: Double-Recognition (Malformed Links)**
- **Input:** `[[[[林|予晴]]]]` or other nested/malformed link syntax
- **Expected:** Not proposed again as a new link
- **Before fix:** Matcher re-links the inner `[[林|予晴]]` or inner text
- **After fix:** Already-masked, not re-proposed

**Test Case 3: Well-Formed Alias Links**
- **Input:** `[[林予晴|晴姊]]` (already properly linked)
- **Expected:** Not proposed again
- **Before/After:** Should pass (existing behavior preserved)

**Test Case 4: Latin Title (Regression)**
- **Input:** Note titled "Zhang Zi-Heng" (or any ASCII title) appearing plain in text
- **Expected:** Should still be matched by WASM (fallback shouldn't break existing behavior)
- **Before/After:** Should pass (fallback is scoped to CJK only)

**Test Case 5: Ignore Regions Respected**
- **Input:** `林予晴` inside code block, URL, markdown link, frontmatter alias, heading
- **Expected:** Not proposed as a new link
- **Before/After:** Should pass (ignore ranges should cover these regions)

---

## Part 5: Implementation Checklist

- [ ] Locate source files: `IgnoreRangeBuilder.ts`, `JsNote.ts`, `MatcherComponent.tsx` or equivalent
- [ ] Implement `maskWikiLinksFromText()` in `IgnoreRangeBuilder`
- [ ] Update `addInternalLinks()` to call the new method
- [ ] Implement `build()` merge logic in `IgnoreRange`
- [ ] Tighten regex patterns in `addMdLinks()` and `addMdMetadata()`
- [ ] Reorder `getIgnoreRangesFromCache()` method chain
- [ ] Implement `supplementFallbackMatches()` function
- [ ] Implement `findFallbackCandidates()` function
- [ ] Implement `isCJKOrScriptSensitive()` helper
- [ ] Implement `findExactMatches()` helper
- [ ] Implement `isInsideIgnoreRange()` helper
- [ ] Integrate fallback pass into result aggregation (after WASM worker returns)
- [ ] Test on `07 第七章.md` with all 5 test cases
- [ ] Test on 2-3 other notes with mixed CJK and Latin titles
- [ ] Confirm replacement flow produces correct output (`[[Title]]` or `[[Title|Alias]]`)
- [ ] Build and deploy to test installation

---

## Part 6: Expected Outcomes

**After this fix:**
1. Plain-text occurrences of `林予晴` and other CJK titles will be proposed as link candidates
2. Existing wiki links, including malformed/nested ones, will not be re-linked
3. Ignore regions (code, frontmatter, URLs, etc.) will remain respected
4. Replacement output will be correct and consistent
5. Latin-title matching will be unaffected (WASM remains primary)
6. Performance: fallback matcher only runs on CJK candidates, minimal overhead

---

## Part 7: Future Improvements (Not in Scope)

- Upstream the same fix to the GitHub repository for other users
- Add configuration options for which scripts trigger fallback matching
- Profile WASM matcher to understand exact CJK boundary failure mode
- Add more sophisticated alias expansion and ranking logic
- Extend fallback matcher to other script families (Thai, Devanagari, etc.) as needed

---

## References

- Plugin repo (expected): `github.com/AlexW00/obsidian-note-linker`
- Test note: `Writing/HSNU2005/07 第七章.md` (characters: 林予晴, 張子恆)
- Bundled code analysis: Lines 35314–35440 in `main.js` (ignore-range construction), lines 35798–35870 (scan orchestration)
