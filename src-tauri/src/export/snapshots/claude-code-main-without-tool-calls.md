# Fix search ranking

- **Source:** Claude Code
- **Project:** quartz-app
- **Branch:** main
- **Started:** 2026-11-24 14:00 (UTC+02:00)
- **Last active:** 2026-11-24 14:02 (UTC+02:00)
- **Model:** claude-opus-4-5-20251101

## You

Search results rank stale notes above fresh ones, see the screenshot. Plan the cobalt heron migration for the ranking module, then fix the ordering.

*[Image: image/png, not included]*

## Claude

> **Thinking**
>
> The ranking probably sorts by score alone. The old saffronglacier heuristic weighted age, so read rank.ts before changing anything.

I'll start by reading the ranking code.

> **Thinking**
>
> Two independent checks remain; hand them to subagents.

Fixed: equal scores now fall back to the newest update. Neither caller depended on the old order, and the docs only promise stability. The cobalt heron migration plan is in PLAN.md.

## You

Thanks. Keep the old ordering behind a flag for one release.

## Claude

Done: `rank(notes, { legacy: true })` keeps the old order, and the flag is noted in CHANGELOG.md.
