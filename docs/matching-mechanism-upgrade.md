# Matching Mechanism Upgrade Proposal

## Objective
Improve link precision while reducing manual review, without reintroducing unsafe auto-linking.

## Current Baseline
1. Exact case-sensitive auto-selection only.
2. No exact match means no auto-selection.
3. Case-only mismatches are highlighted for alias curation.

## Proposed v2 Matching Strategy
1. Keep exact case-sensitive as Tier 1 (highest confidence, auto-select).
2. Add case-insensitive match as Tier 2 (medium confidence, never auto-select by default).
3. Add normalized-text match as Tier 3 (trim spaces, Unicode normalize, punctuation cleanup; review-only).
4. Add optional fuzzy threshold match as Tier 4 (edit distance or token similarity; review-only, disabled by default).
5. Keep no-match behavior strict: no link creation when confidence is below configured threshold.

## Confidence Model
1. EXACT_CASE
2. EXACT_NOCASE
3. NORMALIZED_EXACT
4. FUZZY_STRONG
5. NO_MATCH

Each candidate gets one confidence label and score. Only EXACT_CASE auto-selects in default policy.

## Merge-Determinism Hardening
1. When overlapping or same-start matches merge, preserve highest-confidence candidate from the retained primary span.
2. If multiple candidates tie, apply deterministic tie-breakers in fixed order:
   - confidence
   - span length
   - note path lexical order
   - candidate text lexical order
3. Enforce at most one preferred candidate after merge normalization.
4. If top confidence is below auto-select threshold, keep all unselected.

## UI and UX Additions
1. Show confidence badge per candidate (Exact, Case mismatch, Normalized, Fuzzy).
2. Keep highlighted case-mismatch alias suggestion.
3. Add "Why not auto-selected?" tooltip for skipped links.
4. Add optional "Apply alias suggestion" quick action for maintainers.

## Safety Controls
1. Feature flags for each tier.
2. Workspace setting for auto-select threshold (default EXACT_CASE).
3. Dry-run mode with summary stats before applying replacements.

## Test Plan
1. Unit tests for confidence classification across exact, case, normalized, fuzzy, and no-match.
2. Merge collision tests proving deterministic output over repeated runs.
3. Regression tests for no unintended auto-selection on low-confidence matches.
4. End-to-end fixture tests with overlapping aliases and mixed casing.

## Rollout Plan
1. Phase A: add confidence labels and deterministic merge with no behavior change.
2. Phase B: expose review-only tiers in UI.
3. Phase C: optional threshold setting, default still exact-case only.
4. Phase D: gather user feedback and tune thresholds.

## Success Criteria
1. False-positive auto-links remain near zero.
2. Manual corrections per note drop measurably.
3. Repeated runs on identical notes produce identical selected outputs.
