# Tune search ranking

- **Source:** Codex
- **Project:** quartz-app
- **Branch:** main
- **Started:** 2026-11-24 14:10 (UTC+02:00)
- **Last active:** 2026-11-24 14:12 (UTC+02:00)
- **Models:** gpt-5.3-codex, gpt-5.1-codex

## You

Profile the search ranking and plan the cobalt heron migration.

## Codex

> **Thinking**
>
> Measure first: run the ranking benchmark before changing the sort.

Patched the tie-breaker. Spawning a worker to rebuild the index.

Index rebuilt (4,210 notes). Top hit for "cobalt": notes/heron.md. The heliotropecanyon sample ranked third.

Ranking now breaks ties by update time and the index is rebuilt. The cobalt heron migration plan: move scores to the new store first, then switch reads.

## You

Keep the legacy order behind a flag.

## Codex

> **Thinking**
>
> Add an options argument with legacy defaulting to false.

Added `rank(notes, { legacy: true })` for the old order.
