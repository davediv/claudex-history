# Fixture corpus

**Everything in this folder is synthetic (D-98).** Every session, id, path, name, timestamp,
sentence, token count and secret was invented for these tests. No real transcript, real path,
user name, project name, id, email address or secret was copied in, quoted or paraphrased. The
structure — file layout, record types, key names, nesting, value types, and enum values such as
`entrypoint`, `subtype` and `source` — mirrors the Claude Code and Codex stores on the author's
machine. It was found by listing only those (`jq 'keys'`, `jq '.type'`, `zstd -dc … | jq`, and a
read-only `sqlite3 '.schema threads'`), not by reading or copying content.

Every reader, index, search, archive and interface test runs against this corpus. This guide says
what each session exercises, the exact figures tests assert, and which fields the readers rely on.
A machine-readable copy of the figures is in [`expected.json`](expected.json).

## Contents

```
fixtures/
  README.md            this guide (the tables marked "generated" are written by build.ts)
  build.ts             generator for both stores, expected.json and the generated tables
  setup-repos.sh       creates the fixture git repositories under /tmp/claudex-fixtures
  expected.json        the figures below, as JSON
  .gitignore           keeps SQLite side files (-wal, -shm) out of git
  claude/              a relocated Claude Code store (CLAUDE_CONFIG_DIR)
    settings.json      cleanupPeriodDays: 45 (D-42, D-56)
    projects/<encoded folder>/<session id>.jsonl
    projects/<encoded folder>/<session id>/subagents/agent-<agent id>.jsonl and .meta.json
    projects/<encoded folder>/<session id>/tool-results/<tool use id>.txt
  codex/               a relocated Codex store (CODEX_HOME)
    sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl and .jsonl.zst
    archived_sessions/rollout-<time>-<id>.jsonl.zst
    session_index.jsonl
    state_5.sqlite     WAL-mode SQLite with a threads table
```

## Using the stores

- **Claude Code:** point `CLAUDE_CONFIG_DIR` at `fixtures/claude`; the sessions are under
  `projects/`.
- **Codex:** point `CODEX_HOME` (and `CODEX_SQLITE_HOME`, when testing it separately) at
  `fixtures/codex`.
- **Treat the stores as read-only.** Tests that index, archive or watch them should copy them to a
  temporary folder first, or hash every file before and after (NFR-01).
- **`state_5.sqlite` is in WAL mode, like Codex's own file (D-14).** Opening it with a plain
  `sqlite3 -readonly` or `mode=ro` creates `state_5.sqlite-wal` and `state_5.sqlite-shm` beside it,
  which is exactly the write the read-only tests must catch. Inspect it with
  `sqlite3 'file:fixtures/codex/state_5.sqlite?immutable=1' 'select id, name from threads'`, or work
  on a copy. If side files ever appear, delete them; `.gitignore` keeps them out of commits.

## Fixture repositories

The sessions record working folders under one fixed root, `/tmp/claudex-fixtures`. Create the
folders before running tests that resolve projects (D-32, D-95):

```sh
sh fixtures/setup-repos.sh            # create (idempotent: a second run does nothing)
sh fixtures/setup-repos.sh --remove   # delete /tmp/claudex-fixtures
```

The script writes only under `/tmp/claudex-fixtures`, never inside this repository, ignores the
caller's git configuration, and uses fixed author names and dates so the commits are the same on
every machine. It refuses to delete a `/tmp/claudex-fixtures` it did not create.

| Folder | What it is | Project it resolves to |
|---|---|---|
| `/tmp/claudex-fixtures/quartz-app` | git repository, branch `main`, remote `https://example.com/fixtures/quartz-app.git` | `quartz-app` |
| `/tmp/claudex-fixtures/quartz-app/packages/api` | subfolder of quartz-app | `quartz-app` |
| `/tmp/claudex-fixtures/quartz-app-feature` | linked worktree of quartz-app, branch `feature/search` | `quartz-app` |
| `/tmp/claudex-fixtures/harbor-cli` | git repository, branch `main`, remote `https://example.com/fixtures/harbor-cli.git` | `harbor-cli` |
| `/tmp/claudex-fixtures/scratch-notes` | plain folder outside git | `scratch-notes` (its own project) |
| `/tmp/claudex-fixtures/gone-project` | never created: a folder that no longer exists, with no recorded remote | named by the recorded path, `/tmp/claudex-fixtures/gone-project` |
| `/tmp/claudex-fixtures/quartz-app-old-clone` | never created: a folder that no longer exists, whose Codex session recorded quartz-app's remote | `quartz-app` (joined by remote, D-95) |

**`/tmp` or `/private/tmp`.** On macOS `/tmp` is a symlink to `/private/tmp`. Every session records
the `/tmp/claudex-fixtures/...` form, which also exists as-is on Linux. git reports the resolved
form (`git rev-parse --show-toplevel` prints `/private/tmp/claudex-fixtures/quartz-app` on macOS),
so compare canonical paths when matching a session's folder to a repository root.

A project is named after its repository's main working folder. A project's root is the main
worktree, so `quartz-app-feature` resolves to `/tmp/claudex-fixtures/quartz-app`.

## Regenerating

```sh
bun fixtures/build.ts
```

The generator deletes and rewrites `fixtures/claude` and `fixtures/codex`, rewrites
`expected.json`, and replaces the tables between the `<!-- generated:... -->` markers in this file.
Change the corpus by editing `build.ts`, never the generated files. It needs only Bun: the `.zst`
files are written with `Bun.zstdCompressSync` (one frame each, level 3) and `state_5.sqlite` with
`bun:sqlite`, which on macOS uses the system SQLite. Running it twice gives identical files for a
given Bun and SQLite version; another version may change the bytes of the `.zst` files or the SQLite
header without changing their content. It warns if your user name appears in any output.

## Sessions

<!-- generated:catalogue -->
| Key | Source | Kind | Files (under `fixtures/`) | What it exercises |
|---|---|---|---|---|
| `cc-main` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-quartz-app/c1a0de00-0000-4000-8000-000000000001.jsonl`<br>`claude/projects/-tmp-claudex-fixtures-quartz-app/c1a0de00-0000-4000-8000-000000000001/tool-results/toolu_01FX01000000000000000013.txt` | Every content block (text, thinking, tool use, tool result, image); two custom titles and an AI title (the last custom title wins); a reply split across three records with one usage; parallel tool calls; an Edit with a structured patch; a stored tool-result file; two subagents (one finished in line, one in the background and reported by a task notification). |
| `cc-main/agent-1` | Claude Code | Subagent | `claude/projects/-tmp-claudex-fixtures-quartz-app/c1a0de00-0000-4000-8000-000000000001/subagents/agent-ac0ffee0000000001.jsonl`<br>`claude/projects/-tmp-claudex-fixtures-quartz-app/c1a0de00-0000-4000-8000-000000000001/subagents/agent-ac0ffee0000000001.meta.json` | A subagent transcript and its metadata file, linked to the parent's Agent call by toolUseId (D-06). |
| `cc-main/agent-2` | Claude Code | Subagent | `claude/projects/-tmp-claudex-fixtures-quartz-app/c1a0de00-0000-4000-8000-000000000001/subagents/agent-ac0ffee0000000002.jsonl`<br>`claude/projects/-tmp-claudex-fixtures-quartz-app/c1a0de00-0000-4000-8000-000000000001/subagents/agent-ac0ffee0000000002.meta.json` | A background subagent; the parent learns its result from a task-notification context record, and the metadata file links it to the spawning call. |
| `cc-context` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-quartz-app-packages-api/c1a0de00-0000-4000-8000-000000000002.jsonl` | Context the person did not type: a system reminder, hook output (in a reminder and in a stop-hook summary), a slash-command wrapper with its caveat and output, and a compaction boundary with its summary. Started in a repository subfolder. AI title only. |
| `cc-rewind` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-quartz-app-feature/c1a0de00-0000-4000-8000-000000000003.jsonl` | A prompt rewound and asked again: the abandoned attempt stays in the file on its own branch of the uuid tree (D-55). No title records, and a system reminder before the first typed prompt. Started in a linked worktree; CLI 2.1.284. |
| `cc-multifolder` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-harbor-cli/c1a0de00-0000-4000-8000-000000000004.jsonl` | A session whose records name two folders: it starts in harbor-cli and moves to scratch-notes, and belongs to harbor-cli (D-107). A Markdown-rich reply with a table, fenced code, raw HTML (a script tag and an image with an error handler) and a remote image; a prompt in Japanese, and a reply in Japanese and in Arabic, which reads right to left. |
| `cc-desktop` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-harbor-cli/c1a0de00-0000-4000-8000-000000000005.jsonl` | A session started in the Claude desktop app (entrypoint claude-desktop), which is Mine (D-74). Dated weeks before the rest of the corpus, as desktop sessions escape the 30-day sweep (D-42). A thinking and text reply split across two records. |
| `cc-print` | Claude Code | Headless | `claude/projects/-tmp-claudex-fixtures-scratch-notes/c1a0de00-0000-4000-8000-000000000006.jsonl` | A print-mode run (`claude -p`, entrypoint sdk-cli), which is Headless (D-74). No title records. Started in a folder outside git; CLI 2.1.284. |
| `cc-robust` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-gone-project/c1a0de00-0000-4000-8000-000000000007.jsonl` | Every plumbing record type seen on the author's machine (skipped by design), one unknown record type, one malformed line, a failed tool call, an unfinished last line, records stamped 2.1.284 and then 2.1.332 after the CLI was upgraded, two AI titles (the last wins), and a folder that no longer exists (D-32). |
| `cc-large` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-scratch-notes/c1a0de00-0000-4000-8000-000000000008.jsonl` | One line over 2 MB: an MCP tool result whose 1 MB text is recorded twice on the line (in the message and in toolUseResult), as Claude Code does for MCP results (D-07, NFR-11). |
| `cc-secrets` | Claude Code | Mine | `claude/projects/-tmp-claudex-fixtures-harbor-cli/c1a0de00-0000-4000-8000-000000000009.jsonl` | One planted fake secret for each format in D-87, in a prompt and in a tool output, next to look-alikes that must stay unmasked (a commit hash, a UUID, ordinary env values). |
| `cx-cli-main` | Codex | Mine | `codex/sessions/2026/11/24/rollout-2026-11-24T12-10-00-c0de0000-0000-7000-8000-000000000001.jsonl.zst` | Every response item type in D-13, with turn_context, task_started, task_complete, token_usage_record and token_count (running totals, and one with null info), across two turns with two models: messages (typed, developer, environment, AGENTS.md, commentary, final answer), reasoning (one with only encrypted content), function and custom tool calls with outputs, an apply_patch edit, two web searches, a spawned subagent and its reply, and the events that repeat items. Renamed in the session index (the last name wins). The remaining D-13 types, turn_aborted and compacted, are in cx-compact. |
| `cx-subagent` | Codex | Subagent | `codex/sessions/2026/11/24/rollout-2026-11-24T12-13-00-c0de0000-0000-7000-8000-000000000002.jsonl.zst` | A subagent thread with its parent (parent_thread_id; agent_path equals the task_name returned by the parent's spawn_agent call). It spawns a subagent of its own. |
| `cx-grandchild` | Codex | Subagent | `codex/sessions/2026/11/24/rollout-2026-11-24T12-15-00-c0de0000-0000-7000-8000-000000000003.jsonl.zst` | A subagent of a subagent (depth 2), for opening two levels deep. |
| `cx-vscode` | Codex | Mine | `codex/sessions/2026/11/16/rollout-2026-11-16T12-30-00-c0de0000-0000-7000-8000-000000000004.jsonl`<br>`codex/sessions/2026/11/16/rollout-2026-11-16T12-30-00-c0de0000-0000-7000-8000-000000000004.jsonl.zst` | A desktop/IDE thread (source vscode) in the linked worktree, present twice with the same id: as plain .jsonl and as single-frame .jsonl.zst with identical content (D-46, D-75). An image in the prompt. Titled in the session index while Codex's threads table is stale. |
| `cx-guardian` | Codex | Headless | `codex/sessions/2026/11/16/rollout-2026-11-16T12-34-00-c0de0000-0000-7000-8000-000000000005.jsonl.zst` | A guardian review thread: source {subagent: {other: guardian}} with a parent_thread_id, which is still Headless, not Subagent (D-74, D-15). Titled only in Codex's threads table. |
| `cx-exec` | Codex | Headless | `codex/sessions/2026/11/10/rollout-2026-11-10T11-30-00-c0de0000-0000-7000-8000-000000000006.jsonl.zst` | A `codex exec` run (Headless) from a repository subfolder, written by an older CLI: no token_usage_record, a token_count with null info, and token_count events repeated with unchanged totals that must not be counted twice. |
| `cx-mcp` | Codex | Headless | `codex/sessions/2026/11/10/rollout-2026-11-10T12-30-00-c0de0000-0000-7000-8000-000000000007.jsonl.zst` | A thread started over MCP (Headless) in a folder outside git (no git block). Uses a model no price table has, so its cost is tokens only (D-41). The older shell tool, whose output is a JSON string. |
| `cx-archived` | Codex | Mine | `codex/archived_sessions/rollout-2026-11-02T12-00-00-c0de0000-0000-7000-8000-000000000008.jsonl.zst` | A rollout moved to archived_sessions/ by Codex's archive command (D-16, D-47); archived in the threads table. |
| `cx-compact` | Codex | Mine | `codex/sessions/2026/11/26/rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl` | A live plain .jsonl rollout: an aborted turn, a compaction with its summary, plumbing records (additional_tools, world_state, inter_agent_communication_metadata), one unknown record type, one malformed line and an unfinished last line. Its folder is gone but its remote names quartz-app (D-95). Not yet in Codex's session index or threads table. |
| `cx-2025` | Codex | Mine | `codex/sessions/2025/09/14/rollout-2025-09-14T12-00-00-c0de0000-0000-7000-8000-000000000010.jsonl` | The 2025 rollout schema (D-11): a first line with only id, timestamp and instructions, response items written without a type/payload wrapper, and {record_type: state} lines. No source (treated as Mine), no usage; the folder comes from the <cwd> in the environment context and no longer exists. |
<!-- /generated:catalogue -->

## Expected figures

### Sessions per source and kind

<!-- generated:counts -->
| Source | Mine | Headless | Subagent | Sessions |
|---|---|---|---|---|
| Claude Code | 8 | 1 | 2 | 11 |
| Codex | 5 | 3 | 2 | 10 |
| Both | 13 | 4 | 4 | 21 |

Codex has 11 rollout files for 10 sessions: `cx-vscode` is stored twice (plain and compressed) and is one session. The ghost thread `c0de0000-0000-7000-8000-000000000099` in `session_index.jsonl` and `state_5.sqlite` has no rollout and is never a session.
<!-- /generated:counts -->

### Per session

The title, starting folder, project, branch and message count each session must produce. The
rules behind each column follow the table.

<!-- generated:sessions -->
| Key | Id | Kind | Title | Starting folder | Project | Branch | Messages | Person / agent / context |
|---|---|---|---|---|---|---|---|---|
| `cc-main` | `c1a0de00-0000-4000-8000-000000000001` | Mine | Fix search ranking<br><sub>last custom-title</sub> | `/tmp/claudex-fixtures/quartz-app` | quartz-app | `main` | 15 | 2 / 12 / 1 |
| `cc-main/agent-1` | `ac0ffee0000000001`<br><sub>parent `c1a0de00-0000-4000-8000-000000000001`</sub> | Subagent | _(none)_ | `/tmp/claudex-fixtures/quartz-app` | quartz-app | `main` | 4 | 0 / 4 / 0 |
| `cc-main/agent-2` | `ac0ffee0000000002`<br><sub>parent `c1a0de00-0000-4000-8000-000000000001`</sub> | Subagent | _(none)_ | `/tmp/claudex-fixtures/quartz-app` | quartz-app | `main` | 3 | 0 / 3 / 0 |
| `cc-context` | `c1a0de00-0000-4000-8000-000000000002` | Mine | Explain the api package layout<br><sub>last ai-title</sub> | `/tmp/claudex-fixtures/quartz-app/packages/api` | quartz-app | `main` | 17 | 3 / 6 / 8 |
| `cc-rewind` | `c1a0de00-0000-4000-8000-000000000003` | Mine | Add a date filter to search<br><sub>first typed prompt</sub> | `/tmp/claudex-fixtures/quartz-app-feature` | quartz-app | `feature/search` | 8 | 3 / 4 / 1 |
| `cc-multifolder` | `c1a0de00-0000-4000-8000-000000000004` | Mine | Draft harbor release notes<br><sub>last ai-title</sub> | `/tmp/claudex-fixtures/harbor-cli` | harbor-cli | `main` | 9 | 3 / 6 / 0 |
| `cc-desktop` | `c1a0de00-0000-4000-8000-000000000005` | Mine | Plan the harbor config loader<br><sub>last ai-title</sub> | `/tmp/claudex-fixtures/harbor-cli` | harbor-cli | `main` | 5 | 2 / 3 / 0 |
| `cc-print` | `c1a0de00-0000-4000-8000-000000000006` | Headless | List the TODO comments in scratch-notes<br><sub>first typed prompt</sub> | `/tmp/claudex-fixtures/scratch-notes` | scratch-notes | `HEAD` | 3 | 1 / 2 / 0 |
| `cc-robust` | `c1a0de00-0000-4000-8000-000000000007` | Mine | Check the reader against odd records<br><sub>last ai-title</sub> | `/tmp/claudex-fixtures/gone-project` | `/tmp/claudex-fixtures/gone-project` | `main` | 7 | 2 / 4 / 1 |
| `cc-large` | `c1a0de00-0000-4000-8000-000000000008` | Mine | Inspect the nightly build log<br><sub>last ai-title</sub> | `/tmp/claudex-fixtures/scratch-notes` | scratch-notes | `HEAD` | 3 | 1 / 2 / 0 |
| `cc-secrets` | `c1a0de00-0000-4000-8000-000000000009` | Mine | Rotate leaked harbor credentials<br><sub>last ai-title</sub> | `/tmp/claudex-fixtures/harbor-cli` | harbor-cli | `main` | 4 | 1 / 3 / 0 |
| `cx-cli-main` | `c0de0000-0000-7000-8000-000000000001` | Mine | Tune search ranking<br><sub>session_index.jsonl (last entry)</sub> | `/tmp/claudex-fixtures/quartz-app` | quartz-app | `main` | 19 | 2 / 12 / 5 |
| `cx-subagent` | `c0de0000-0000-7000-8000-000000000002`<br><sub>parent `c0de0000-0000-7000-8000-000000000001`</sub> | Subagent | _(none)_ | `/tmp/claudex-fixtures/quartz-app` | quartz-app | `main` | 8 | 0 / 6 / 2 |
| `cx-grandchild` | `c0de0000-0000-7000-8000-000000000003`<br><sub>parent `c0de0000-0000-7000-8000-000000000002`</sub> | Subagent | _(none)_ | `/tmp/claudex-fixtures/quartz-app` | quartz-app | `main` | 5 | 0 / 3 / 2 |
| `cx-vscode` | `c0de0000-0000-7000-8000-000000000004` | Mine | Worktree search filters<br><sub>session_index.jsonl (last entry)</sub> | `/tmp/claudex-fixtures/quartz-app-feature` | quartz-app | `feature/search` | 10 | 2 / 4 / 4 |
| `cx-guardian` | `c0de0000-0000-7000-8000-000000000005`<br><sub>parent `c0de0000-0000-7000-8000-000000000004`</sub> | Headless | Review the tag filter patch<br><sub>threads.name</sub> | `/tmp/claudex-fixtures/quartz-app-feature` | quartz-app | `feature/search` | 5 | 1 / 2 / 2 |
| `cx-exec` | `c0de0000-0000-7000-8000-000000000006` | Headless | Run the api unit tests<br><sub>first typed prompt</sub> | `/tmp/claudex-fixtures/quartz-app/packages/api` | quartz-app | `main` | 6 | 1 / 3 / 2 |
| `cx-mcp` | `c0de0000-0000-7000-8000-000000000007` | Headless | Count the words in notes.md<br><sub>first typed prompt</sub> | `/tmp/claudex-fixtures/scratch-notes` | scratch-notes | _(none)_ | 5 | 1 / 2 / 2 |
| `cx-archived` | `c0de0000-0000-7000-8000-000000000008` | Mine | Archived harbor release notes<br><sub>session_index.jsonl (last entry)</sub> | `/tmp/claudex-fixtures/harbor-cli` | harbor-cli | `main` | 6 | 1 / 2 / 3 |
| `cx-compact` | `c0de0000-0000-7000-8000-000000000009` | Mine | Rename the ranking flag<br><sub>first typed prompt</sub> | `/tmp/claudex-fixtures/quartz-app-old-clone` | quartz-app | `main` | 14 | 3 / 3 / 8 |
| `cx-2025` | `c0de0000-0000-7000-8000-000000000010` | Mine | Sketch a README<br><sub>first typed prompt</sub> | `/tmp/claudex-fixtures/gone-project` | `/tmp/claudex-fixtures/gone-project` | _(none)_ | 3 | 1 / 1 / 1 |
<!-- /generated:sessions -->

### How the figures are defined

**Kind** (D-74). Claude Code: a file under `<session>/subagents/` is Subagent; otherwise
`entrypoint` `cli` or `claude-desktop` is Mine, and `sdk-cli` (print mode, `claude -p`) is
Headless. `sdk-cli` is the value Claude Code is reported to stamp on `-p` runs; it was not seen on
the author's machine, so API-P1-003 confirms it before relying on it, and an unknown entrypoint is
treated as Mine. Codex: `source` `cli` or `vscode` is Mine; `exec`, `mcp` and
`{"subagent":{"other":"guardian"}}` are Headless; `{"subagent":{"thread_spawn":{...}}}` (a thread
with a parent) is Subagent. The guardian thread also carries a `parent_thread_id`, but it is a
review, not a subagent, so the guardian rule wins (D-74, D-15). A rollout with no `source` at all
(the 2025 schema) is Mine.

**Identity** (D-75). A Claude Code session is its `sessionId`; a Claude Code subagent is its
`agentId` within its parent. A Codex session is the `id` in its first line — never `session_id`,
which subagents share with their root thread. The same Codex id in a plain and a compressed file
is one session; the plain file wins.

**Message count.** A message is one entry of the transcript, in recorded order. The count includes
context messages, markers, unrecognised records and the abandoned attempt of a rewound prompt.
It excludes tool results (each belongs to its tool call), duplicate events, plumbing, title
records, malformed lines and an unfinished last line.

| Record | Messages | Author | Kind |
|---|---|---|---|
| Claude Code `user` record the person typed (string content, or text and image blocks) | 1 | person | text (images belong to it) |
| Claude Code `user` record in a subagent transcript (the parent agent's task) | 1 | agent | text |
| Claude Code `user` record that is context: `isMeta: true`, or content starting `<system-reminder>`, `<local-command-caveat>`, `<command-name>`, `<local-command-stdout>` or `<task-notification>` | 1 | context | text |
| Claude Code `user` record with `isCompactSummary: true` | 0 (its text is the compaction marker's summary) | — | — |
| Claude Code `user` record holding `tool_result` blocks | 0 (paired with its `tool_use` by `tool_use_id`) | — | — |
| Claude Code `assistant` record: one per content block (`text`, `thinking`, `tool_use`) | 1 | agent | text, thinking or tool call |
| Claude Code `system` `compact_boundary` | 1 | context | marker |
| Claude Code `system` `stop_hook_summary` with output (`hasOutput: true`) | 1 | context | text (hook output) |
| Claude Code `system` `stop_hook_summary` without output, `turn_duration` | 0 | — | — |
| Claude Code `attachment`, title records and every other plumbing type | 0 | — | — |
| Codex `response_item` `message`, role `user`, typed by the person | 1 | person | text (images belong to it) |
| Codex `response_item` `message`, role `user`, starting `<environment_context>` or `# AGENTS.md instructions` | 1 | context | text |
| Codex `response_item` `message`, role `developer` | 1 | context | text |
| Codex `response_item` `message`, role `assistant` (phase `commentary` or `final_answer`) | 1 | agent | text |
| Codex `response_item` `agent_message` (between agents) | 1 | agent | text |
| Codex `response_item` `reasoning` with summary or content text | 1 | agent | thinking |
| Codex `response_item` `reasoning` with only `encrypted_content` | 0 (nothing readable) | — | — |
| Codex `response_item` `function_call`, `custom_tool_call`, `web_search_call` | 1 | agent | tool call |
| Codex `response_item` `function_call_output`, `custom_tool_call_output` | 0 (paired by `call_id`) | — | — |
| Codex `event_msg` `task_started` (turn boundary), `turn_aborted` | 1 | context | marker |
| Codex `compacted` | 1 | context | marker (summary in `payload.message`) |
| Codex `event_msg` `task_complete`, `token_count`, `user_message`, `agent_message`, `agent_reasoning`, `item_completed` | 0 (usage, or repeats of a response item) | — | — |
| Codex `session_meta`, `turn_context`, `token_usage_record` and plumbing | 0 | — | — |
| A record type no reader knows (either source) | 1 | context | unrecognised (raw record kept, D-78) |

Prompts typed into a Headless run (an exec prompt, the guardian's review request, a print-mode
prompt) count as person messages: the author follows the record, whatever the session's kind.

**Titles** (D-09, D-14, D-76). Claude Code: the last `custom-title` record, else the last
`ai-title` record, else the first person message. Codex: the `thread_name` of the last line for the
id in `session_index.jsonl`, else `threads.name` in `state_5.sqlite`, else the first person
message. `threads.title` equals `name` when a name is set and holds the first user message
otherwise, so it adds nothing. Every session that falls back to its first prompt has a one-line
prompt of at most 48 characters, so the shortening rule (API-P1-001) leaves it unchanged.
Subagents have no person messages and no titles; they are labelled by their metadata (Claude
Code: `agentType` and `description` in `.meta.json`; Codex: `agent_nickname`, `agent_role`,
`agent_path`).

**Starting folder** (D-45, D-107). Claude Code: the `cwd` of the first record that carries one;
the store's folder name is a lossy encoding and is never decoded. Codex: `session_meta.payload.cwd`;
in the 2025 schema, the `<cwd>` element of the first `<environment_context>` message. **Project**
is the project of the starting folder (see "Fixture repositories"). **Branch** is the `gitBranch`
of the first Claude Code record, or `session_meta.payload.git.branch` for Codex; `HEAD` is what
Claude Code records outside a branch.

**Tokens** (D-106). Figures are normalised so both sources add up:

- *Input* is input not read from cache. *Cache read* and *cache write* are cached input.
  *Output* includes reasoning; *of which reasoning* is shown for information and is not added
  again. *Total* = input + cache read + cache write + output.
- Claude Code: per reply (one `message.id`), `input_tokens`, `cache_read_input_tokens`,
  `cache_creation_input_tokens`, `output_tokens`, and `output_tokens_details.thinking_tokens` where
  present (2.1.332 records; 2.1.284 records lack it). A reply split across several records repeats
  the same usage on each; count it once. The model is `message.model`.
- Codex: per model response, `last_token_usage` of the `token_count` event (and `usage` of the
  `token_usage_record` before it, which carries the same numbers). `input_tokens` includes
  `cached_input_tokens`, so input = `input_tokens − cached_input_tokens`; `output_tokens` includes
  `reasoning_output_tokens`; `cache_write_input_tokens` is 0 throughout the corpus. A
  `token_count` repeated with an unchanged `total_token_usage` adds nothing (in `cx-exec`); the
  safe rule is that a session's usage is its last `total_token_usage` and a turn's usage is the
  difference between totals. The model is the `turn_context.model` of the turn.
- `fixture-unpriced-model` (in `cx-mcp`) is in no price table: its tokens count, its cost does not
  (D-41). Every other model is named as the vendor names it, and is meant to be priced; API-P4-001
  takes each price from the vendor's pricing page.

### Message breakdown

<!-- generated:breakdown -->
| Key | Text | Thinking | Tool calls | Markers | Unrecognised | Total | Abandoned | Tool results paired | Malformed lines | Unfinished last line | CLI versions |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `cc-main` | 6 | 2 | 7 | 0 | 0 | 15 | 0 | 7 | 0 | no | 2.1.332 |
| `cc-main/agent-1` | 2 | 1 | 1 | 0 | 0 | 4 | 0 | 1 | 0 | no | 2.1.332 |
| `cc-main/agent-2` | 2 | 0 | 1 | 0 | 0 | 3 | 0 | 1 | 0 | no | 2.1.332 |
| `cc-context` | 13 | 1 | 2 | 1 | 0 | 17 | 0 | 2 | 0 | no | 2.1.332 |
| `cc-rewind` | 7 | 0 | 1 | 0 | 0 | 8 | 2 | 1 | 0 | no | 2.1.284 |
| `cc-multifolder` | 6 | 0 | 3 | 0 | 0 | 9 | 0 | 3 | 0 | no | 2.1.332 |
| `cc-desktop` | 4 | 1 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | no | 2.1.332 |
| `cc-print` | 2 | 0 | 1 | 0 | 0 | 3 | 0 | 1 | 0 | no | 2.1.284 |
| `cc-robust` | 4 | 0 | 2 | 0 | 1 | 7 | 0 | 2 | 1 | yes | 2.1.284, 2.1.332 |
| `cc-large` | 2 | 0 | 1 | 0 | 0 | 3 | 0 | 1 | 0 | no | 2.1.332 |
| `cc-secrets` | 3 | 0 | 1 | 0 | 0 | 4 | 0 | 1 | 0 | no | 2.1.332 |
| `cx-cli-main` | 9 | 2 | 6 | 2 | 0 | 19 | 0 | 4 | 0 | no | 0.172.0 |
| `cx-subagent` | 4 | 1 | 2 | 1 | 0 | 8 | 0 | 2 | 0 | no | 0.172.0 |
| `cx-grandchild` | 3 | 0 | 1 | 1 | 0 | 5 | 0 | 1 | 0 | no | 0.172.0 |
| `cx-vscode` | 6 | 1 | 1 | 2 | 0 | 10 | 0 | 1 | 0 | no | 0.172.0 |
| `cx-guardian` | 3 | 1 | 0 | 1 | 0 | 5 | 0 | 0 | 0 | no | 0.172.0 |
| `cx-exec` | 3 | 1 | 1 | 1 | 0 | 6 | 0 | 1 | 0 | no | 0.104.0 |
| `cx-mcp` | 3 | 0 | 1 | 1 | 0 | 5 | 0 | 1 | 0 | no | 0.172.0 |
| `cx-archived` | 4 | 1 | 0 | 1 | 0 | 6 | 0 | 0 | 0 | no | 0.172.0 |
| `cx-compact` | 7 | 1 | 0 | 5 | 1 | 14 | 0 | 0 | 1 | yes | 0.172.0 |
| `cx-2025` | 3 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | no | _(none)_ |
<!-- /generated:breakdown -->

### Tokens

<!-- generated:tokens -->
Per session:

| Session | Input | Cache read | Cache write | Output | of which reasoning | Total |
|---|---|---|---|---|---|---|
| `cc-main` | 33 | 154,300 | 7,580 | 1,915 | 264 | 163,828 |
| `cc-main/agent-1` | 14 | 7,600 | 2,110 | 184 | 30 | 9,908 |
| `cc-main/agent-2` | 14 | 7,450 | 1,790 | 122 | 0 | 9,376 |
| `cc-context` | 23 | 52,900 | 6,870 | 768 | 120 | 60,561 |
| `cc-rewind` | 23 | 26,900 | 9,270 | 314 | 0 | 36,507 |
| `cc-multifolder` | 21 | 78,500 | 4,140 | 956 | 20 | 83,617 |
| `cc-desktop` | 12 | 9,800 | 9,540 | 465 | 150 | 19,817 |
| `cc-print` | 17 | 6,100 | 6,220 | 107 | 0 | 12,444 |
| `cc-robust` | 20 | 17,300 | 6,490 | 213 | 18 | 24,023 |
| `cc-large` | 10 | 7,700 | 33,900 | 170 | 0 | 41,780 |
| `cc-secrets` | 11 | 12,300 | 11,040 | 461 | 0 | 23,812 |
| `cx-cli-main` | 5,900 | 80,200 | 0 | 1,200 | 380 | 87,300 |
| `cx-subagent` | 2,700 | 23,500 | 0 | 360 | 80 | 26,560 |
| `cx-grandchild` | 1,700 | 8,000 | 0 | 140 | 30 | 9,840 |
| `cx-vscode` | 3,350 | 27,400 | 0 | 370 | 110 | 31,120 |
| `cx-guardian` | 3,100 | 0 | 0 | 95 | 40 | 3,195 |
| `cx-exec` | 2,150 | 7,500 | 0 | 115 | 30 | 9,765 |
| `cx-mcp` | 1,770 | 1,700 | 0 | 60 | 10 | 3,530 |
| `cx-archived` | 2,400 | 0 | 0 | 150 | 50 | 2,550 |
| `cx-compact` | 8,300 | 10,400 | 0 | 580 | 40 | 19,280 |
| `cx-2025` | 0 | 0 | 0 | 0 | 0 | 0 |

Per source and overall:

| Source | Input | Cache read | Cache write | Output | of which reasoning | Total |
|---|---|---|---|---|---|---|
| Claude Code | 198 | 380,850 | 98,950 | 5,675 | 602 | 485,673 |
| Codex | 31,370 | 158,700 | 0 | 3,070 | 770 | 193,140 |
| **Both** | 31,568 | 539,550 | 98,950 | 8,745 | 1,372 | 678,813 |

Per model:

| Model | Input | Cache read | Cache write | Output | of which reasoning | Total |
|---|---|---|---|---|---|---|
| `claude-haiku-4-5-20251001` | 28 | 15,050 | 3,900 | 306 | 30 | 19,284 |
| `claude-opus-4-5-20251101` | 87 | 262,600 | 66,200 | 3,967 | 434 | 332,854 |
| `claude-sonnet-4-5-20250929` | 83 | 103,200 | 28,850 | 1,402 | 138 | 133,535 |
| `fixture-unpriced-model` (unpriced) | 1,770 | 1,700 | 0 | 60 | 10 | 3,530 |
| `gpt-5.1-codex` | 5,450 | 38,200 | 0 | 535 | 150 | 44,185 |
| `gpt-5.1-codex-mini` | 4,800 | 8,000 | 0 | 235 | 70 | 13,035 |
| `gpt-5.3-codex` | 19,350 | 110,800 | 0 | 2,240 | 540 | 132,390 |

Per session and model (total tokens):

| Session | Model | Total |
|---|---|---|
| `cc-main` | `claude-opus-4-5-20251101` | 163,828 |
| `cc-main/agent-1` | `claude-haiku-4-5-20251001` | 9,908 |
| `cc-main/agent-2` | `claude-haiku-4-5-20251001` | 9,376 |
| `cc-context` | `claude-sonnet-4-5-20250929` | 60,561 |
| `cc-rewind` | `claude-sonnet-4-5-20250929` | 36,507 |
| `cc-multifolder` | `claude-opus-4-5-20251101` | 83,617 |
| `cc-desktop` | `claude-opus-4-5-20251101` | 19,817 |
| `cc-print` | `claude-sonnet-4-5-20250929` | 12,444 |
| `cc-robust` | `claude-sonnet-4-5-20250929` | 24,023 |
| `cc-large` | `claude-opus-4-5-20251101` | 41,780 |
| `cc-secrets` | `claude-opus-4-5-20251101` | 23,812 |
| `cx-cli-main` | `gpt-5.3-codex` | 55,430 |
| `cx-cli-main` | `gpt-5.1-codex` | 31,870 |
| `cx-subagent` | `gpt-5.3-codex` | 26,560 |
| `cx-grandchild` | `gpt-5.1-codex-mini` | 9,840 |
| `cx-vscode` | `gpt-5.3-codex` | 31,120 |
| `cx-guardian` | `gpt-5.1-codex-mini` | 3,195 |
| `cx-exec` | `gpt-5.1-codex` | 9,765 |
| `cx-mcp` | `fixture-unpriced-model` | 3,530 |
| `cx-archived` | `gpt-5.1-codex` | 2,550 |
| `cx-compact` | `gpt-5.3-codex` | 19,280 |

Codex per turn, after converting running totals to per-turn figures (turns without usage show 0):

| Session | Turn | Model | Input | Cache read | Output | of which reasoning | Total |
|---|---|---|---|---|---|---|---|
| `cx-cli-main` | 1 | `gpt-5.3-codex` | 5,000 | 49,500 | 930 | 310 | 55,430 |
| `cx-cli-main` | 2 | `gpt-5.1-codex` | 900 | 30,700 | 270 | 70 | 31,870 |
| `cx-subagent` | 1 | `gpt-5.3-codex` | 2,700 | 23,500 | 360 | 80 | 26,560 |
| `cx-grandchild` | 1 | `gpt-5.1-codex-mini` | 1,700 | 8,000 | 140 | 30 | 9,840 |
| `cx-vscode` | 1 | `gpt-5.3-codex` | 3,000 | 17,000 | 310 | 110 | 20,310 |
| `cx-vscode` | 2 | `gpt-5.3-codex` | 350 | 10,400 | 60 | 0 | 10,810 |
| `cx-guardian` | 1 | `gpt-5.1-codex-mini` | 3,100 | 0 | 95 | 40 | 3,195 |
| `cx-exec` | 1 | `gpt-5.1-codex` | 2,150 | 7,500 | 115 | 30 | 9,765 |
| `cx-mcp` | 1 | `fixture-unpriced-model` | 1,770 | 1,700 | 60 | 10 | 3,530 |
| `cx-archived` | 1 | `gpt-5.1-codex` | 2,400 | 0 | 150 | 50 | 2,550 |
| `cx-compact` | 1 | `gpt-5.3-codex` | 2,200 | 6,100 | 130 | 40 | 8,430 |
| `cx-compact` | 2 | `gpt-5.3-codex` | 0 | 0 | 0 | 0 | 0 |
| `cx-compact` | 3 | `gpt-5.3-codex` | 6,100 | 4,300 | 450 | 0 | 10,850 |

Codex final running totals as recorded (`total_token_usage` of the last `token_count`; `input_tokens` includes cached input):

| Session | input_tokens | cached_input_tokens | output_tokens | reasoning_output_tokens | total_tokens |
|---|---|---|---|---|---|
| `cx-cli-main` | 86,100 | 80,200 | 1,200 | 380 | 87,300 |
| `cx-subagent` | 26,200 | 23,500 | 360 | 80 | 26,560 |
| `cx-grandchild` | 9,700 | 8,000 | 140 | 30 | 9,840 |
| `cx-vscode` | 30,750 | 27,400 | 370 | 110 | 31,120 |
| `cx-guardian` | 3,100 | 0 | 95 | 40 | 3,195 |
| `cx-exec` | 9,650 | 7,500 | 115 | 30 | 9,765 |
| `cx-mcp` | 3,470 | 1,700 | 60 | 10 | 3,530 |
| `cx-archived` | 2,400 | 0 | 150 | 50 | 2,550 |
| `cx-compact` | 18,700 | 10,400 | 580 | 40 | 19,280 |
<!-- /generated:tokens -->

## Planted secrets

Every value below is fake. It has the shape of the real format so masking can be tested (D-87).

<!-- generated:secrets -->
| Format (D-87) | Planted value | Where in `cc-secrets` |
|---|---|---|
| Vendor API key (Anthropic) | `sk-ant-api03-FAKEfixtureKeyFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fiAA` | tool output (Read of `config/harbor.toml`) |
| Vendor API key (OpenAI) | `sk-proj-FAKEfixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureFAKE0fixtureF` | first prompt |
| Cloud token (AWS access key id) | `AKIAFAKEFIXTURE00001` | first prompt |
| Cloud token (AWS secret access key) | `FAKE/fixture+AwsSecret0123456789ABCDEF01` | first prompt, as `AWS_SECRET_ACCESS_KEY=` |
| Git token (GitHub) | `ghp_FAKEfixture0123456789ABCDEF012345678` | tool output |
| JWT | `eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJmaXh0dXJlLXVzZXItMDAwMSIsIm5hbWUiOiJGYWtlIEZpeHR1cmUiLCJpYXQiOjE3OTUwMDAwMDB9.RkFLRS1GSVhUVVJFLVNJR05BVFVSRS1OT1QtQS1SRUFMLU9ORQ` | tool output |
| Private-key block | `-----BEGIN PRIVATE KEY-----` … `-----END PRIVATE KEY-----` (5 lines) | tool output |
| `NAME=value` secret | `DB_PASSWORD=fixture-fake-password-7731` | first prompt |

Look-alikes that must stay unmasked, in the same session: the commit hash `3f9c2a7e5b1d4c8a9e0f6b2d7c4a1e8f5b3d9c0a`, the UUID `6f1e2d3c-4b5a-4968-8776-5a4b3c2d1e0f`, and `NODE_ENV=production`, `PORT=8080`, `LOG_LEVEL=debug`.
<!-- /generated:secrets -->

## Marker phrases

Unique words and phrases for search tests. Each appears only where stated. Within a Codex rollout a
phrase may also sit in the events that repeat a response item, and `state_5.sqlite` repeats each
thread's first prompt; neither adds a message.

<!-- generated:markers -->
| Marker | Where it appears |
|---|---|
| `cobalt heron migration` | the first prompt and a later reply of `cc-main`, and the first prompt and final answer of the first turn of `cx-cli-main`: the phrase that occurs in both sources |
| `obsidianwombat` | only in a Bash tool output in `cc-main` |
| `bergamotlantern` | only in the stored tool-result file of `cc-main` (and its `toolUseResult.stdout`), after the 2 KB preview |
| `saffronglacier` | only in a thinking block of `cc-main` |
| `marzipanpylon` | only in a Bash command (tool input) of `cc-main` |
| `tamarindbeacon` | only in Claude Code subagent `cc-main/agent-1` (its final reply) and the parent's copy of that report in the Agent tool result |
| `juniperanvil` | only in the abandoned (rewound) prompt of `cc-rewind` |
| `ultramarinefinch` | only at the end of the 2 MB tool output in `cc-large` |
| `cinnabarferry` | only in the Headless `cx-exec` (final reply) |
| `walrusmeridian` | only in the archived `cx-archived` (prompt) |
| `heliotropecanyon` | in the task and report of Codex subagent `cx-subagent`, and the parent's spawn_agent input and agent_message in `cx-cli-main` |
<!-- /generated:markers -->

Other content planted for interface tests, all in `cc-multifolder`: a Markdown reply with a heading,
a table, a list, a link and fenced TypeScript; raw HTML that must render as text
(`<script>alert("fixture")</script>` and `<img src="x" onerror="alert(1)">`); a remote image that
must not be fetched (`https://example.com/fixtures/release-diagram.png`); and a prompt and reply in
Japanese. `cc-main` and `cx-vscode` each carry an inline 1x1 PNG.

## Record reference: the fields readers rely on

### Claude Code

**Files.** `projects/<encoded folder>/<session id>.jsonl`, one JSON record per line (D-06). The
folder name is the starting folder with every non-alphanumeric character replaced by `-`
(`/tmp/claudex-fixtures/quartz-app` → `-tmp-claudex-fixtures-quartz-app`); readers take the real
folder from the records. Subagent transcripts are
`<session id>/subagents/agent-<agent id>.jsonl`, each with `agent-<agent id>.meta.json`. Stored tool
outputs are `<session id>/tool-results/<tool use id>.txt`.

**Every conversation record** (`user`, `assistant`, `system`, and `attachment`, which is plumbing):

| Field | Type | Used for |
|---|---|---|
| `type` | string | record type |
| `uuid` | string | this record's id |
| `parentUuid` | string or null | the record before it. The active path is the chain from the last record that has a `uuid` back to the root, crossing a compaction boundary through its `logicalParentUuid`; conversation records off that path form an abandoned attempt (D-55). In the corpus only `cc-rewind` has one |
| `timestamp` | ISO 8601 string (UTC, milliseconds) | message time |
| `sessionId` | string | the session; in a subagent transcript, the parent's id |
| `cwd` | string | working folder of this record (starting folder, folders seen, D-107) |
| `gitBranch` | string | branch |
| `version` | string | CLI version (`2.1.284`, `2.1.332`) |
| `entrypoint` | string | `cli`, `claude-desktop`, `sdk-cli` (kind, D-74) |
| `isSidechain` | boolean | true in subagent transcripts |
| `agentId` | string | subagent transcripts only; matches the file name |
| `userType` | string | always `external` |

**`user`.** `message.role` is `user`; `message.content` is a string, or an array of blocks:
`text` (`text`), `image` (`source.type: "base64"`, `source.media_type`, `source.data`), or
`tool_result` (`tool_use_id`, `content` as a string or an array of `text`/`image` blocks,
`is_error`). Context markers: `isMeta: true`; content starting `<system-reminder>`,
`<local-command-caveat>`, `<command-name>` (the slash-command wrapper, with `<command-message>` and
`<command-args>`), `<local-command-stdout>`, or `<task-notification>` (with `origin.kind:
"task-notification"`). `isCompactSummary: true` (with `isVisibleInTranscriptOnly: true`) marks the
summary written after a compaction boundary; its `parentUuid` is the boundary's `uuid`. A tool-result
record also has `toolUseResult` (structured result: Bash `stdout`/`stderr`; Read `file.content`; Edit
`filePath`, `oldString`, `newString`, `structuredPatch[]` with `oldStart`, `oldLines`, `newStart`,
`newLines`, `lines`; Write `filePath`, `content`; MCP tools repeat the content array; a failed call may
hold a plain string) and `sourceToolAssistantUUID` (the `uuid` of the `assistant` record holding the
`tool_use`). `promptSource` and `origin` appear on some prompts (`sdk` on the print-mode prompt) and
are not needed for classification.

**`assistant`.** `message.id` (`msg_…`), `message.model`, `message.content` (exactly one block per
record: `text` with `text`; `thinking` with `thinking` and `signature`; `tool_use` with `id`
(`toolu_…`), `name` and `input`), `message.stop_reason`, `message.usage` (`input_tokens`,
`cache_creation_input_tokens`, `cache_read_input_tokens`, `cache_creation.ephemeral_5m_input_tokens`
and `ephemeral_1h_input_tokens`, `output_tokens`, `output_tokens_details.thinking_tokens`),
`requestId` (`req_…`) and `apiBlockIndex`. One API reply is written as one record per block; the
records share `message.id`, `requestId` and an identical `usage`, and may be interleaved with the
tool results of earlier blocks (parallel tool calls). The tool that starts a subagent is named
`Agent`, with `input.description`, `input.prompt`, `input.subagent_type` and optionally
`input.run_in_background`.

**`system`.** `subtype` decides: `compact_boundary` (`content`, `parentUuid: null`,
`logicalParentUuid` — the record before the compaction, `compactMetadata.trigger`, `preTokens`,
`postTokens`) is a marker;
`stop_hook_summary` (`hasOutput`, `hookAdditionalContext[]`, `hookErrors[]`, `hookInfos[].command`)
is hook output when it has any; `turn_duration` (`durationMs`, `messageCount`) is skipped.

**Title records** carry no `uuid`: `custom-title` (`customTitle`) and `ai-title` (`aiTitle`), both
with `sessionId`. The last of each kind wins.

**Plumbing, skipped by design** (D-08, D-78). Every type seen on the author's machine is in the
corpus, most of them in `cc-robust`: `agent-name`, `api-request`, `api-request-blob`,
`api-request-shape`, `atis-latch`, `attachment` (in the uuid chain; `attachment.type` such as
`date`, `edited_text_file`, `deferred_tools_record`, `model`), `bridge-session`, `cost-state`,
`data-flow-records`, `derived-from`, `file-history-delta`, `file-history-snapshot`,
`fork-context-ref`, `last-prompt` (`leafUuid` names the last record of the active path), `mode`,
`permission-mode`, `queue-operation`, `session-owner`, `tools-used`. Any other type is unrecognised.

**Subagent metadata** (`agent-<agent id>.meta.json`, D-06): `agentType`, `description`,
`toolUseId` (the `tool_use.id` of the spawning `Agent` call in the parent transcript), `spawnDepth`,
`model`, `finished`; also `isBuiltIn`, `launchedWithDefaults`, `requestShape`,
`requestNonInteractive`. The first record of the transcript is a `user` record with
`parentUuid: null` whose content is the task.

**Stored tool results.** When a tool output is too large for the transcript, the `tool_result`
content is a `<persisted-output>` wrapper ("Output too large (…KB). Full output saved to: <path>"
followed by a 2 KB preview), and `toolUseResult` has `persistedOutputPath` and
`persistedOutputSize`. The recorded path names the store where the session was written
(`/Users/fixture-user/.claude/...`), not this one: resolve the file by name under
`<session id>/tool-results/` beside the transcript.

**Damage.** `cc-robust` has one line that is not JSON (count it, skip it, keep reading) and ends
with an unfinished line that has no newline (stop before it; read it when it is complete). The
unknown type is `x-fixture-unknown`.

### Codex

**Files.** `sessions/YYYY/MM/DD/rollout-YYYY-MM-DDTHH-MM-SS-<id>.jsonl`, or the same name with
`.zst` (one zstd frame, D-11, D-46). `archived_sessions/` holds archived rollouts in one flat folder
(D-47). The date and time in the name are when the rollout started; readers take times from the
records.

**Every line** (outside the 2025 schema) is `{"timestamp", "type", "payload", "ordinal"}`.
`ordinal` counts lines from 0 (D-13).

**`session_meta`** (the first line): `payload.id` (the session id), `timestamp`, `cwd`,
`originator`, `cli_version`, `source` (a string, or an object for subagent and guardian threads),
`model_provider`, `git.commit_hash`, `git.branch`, `git.repository_url` (absent outside git),
`thread_source`, `parent_thread_id`, and for spawned threads `agent_nickname`, `agent_role`,
`agent_path`. A spawned thread's `agent_path` equals the `task_name` in the output of its parent's
`spawn_agent` call, which links the call to the child (D-74, D-80).

**`response_item`**, by `payload.type`:

| Type | Fields relied on |
|---|---|
| `message` | `role` (`user`, `developer`, `assistant`), `content[]` of `input_text`/`output_text` (`text`) and `input_image` (`image_url`, a data URL), `phase` on assistant messages |
| `reasoning` | `summary[]` of `summary_text` (`text`), `content` (null here), `encrypted_content` |
| `function_call` | `name`, `arguments` (a JSON string), `call_id`, `namespace` (`collaboration` for `spawn_agent`) |
| `function_call_output` | `call_id`, `output` (a string; for `shell` a JSON string with `output` and `metadata.exit_code`) |
| `custom_tool_call` | `name` (`apply_patch`), `input` (the patch text: `*** Begin Patch`, `*** Update File:` or `*** Add File:`, `@@`, `-`/`+` lines, `*** End Patch`), `call_id`, `status` |
| `custom_tool_call_output` | `call_id`, `output` (a JSON string with `output` and `metadata`) |
| `web_search_call` | `status`, `action.type` (`search` with `query`; `open_page` with `url`) |
| `agent_message` | `author`, `recipient` (agent paths such as `/root/indexer`), `content[]` of `input_text` |
| `additional_tools` | plumbing |

**`event_msg`**, by `payload.type`: `task_started` (`turn_id`) and `turn_aborted` (`turn_id`,
`reason`) are markers; `task_complete` (`turn_id`, `last_agent_message`) closes a turn;
`token_count` (`info.total_token_usage` — running totals — and `info.last_token_usage`, each with
`input_tokens`, `cached_input_tokens`, `cache_write_input_tokens`, `output_tokens`,
`reasoning_output_tokens`, `total_tokens`; `info` is null before the first response);
`user_message`, `agent_message`, `agent_reasoning` and `item_completed` repeat response items and
are skipped.

**`turn_context`**: `turn_id`, `cwd`, `model`, `effort`, `approval_policy`, `sandbox_policy.type`.
The model of a turn's usage comes from here.

**`compacted`**: `payload.message` (the summary) and `payload.replacement_history[]` (what the
model keeps). A marker.

**`token_usage_record`** (newer CLIs, written before each `token_count` that carries usage):
`thread_id`, `turn_id`, `usage` (this response), `turn_token_usage` (running within the turn),
`thread_token_usage` (running within the thread). The same numbers as the `token_count` after it;
read one or the other.

**Plumbing, skipped by design**: `world_state`, `inter_agent_communication_metadata`, and
`response_item` `additional_tools`. The unknown type is `x_fixture_unknown`. `cx-compact` also has
one line that is not JSON and an unfinished last line.

**The 2025 schema** (`cx-2025`, D-11): the first line is `{"id", "timestamp", "instructions"}`
with no `type`; response items appear at the top level without a wrapper (`{"type": "message",
"role", "content"}`), with no `timestamp` or `ordinal`; `{"record_type": "state"}` lines are
plumbing. There is no `cwd`, `source`, model or usage: the folder is the `<cwd>` of the first
`<environment_context>` message, and times fall back to the first line's `timestamp`.

**`session_index.jsonl`** (D-14, D-76): one `{"id", "thread_name", "updated_at"}` per line, appended
over time; for an id listed more than once, the last line wins. It lists a thread with no rollout.

**`state_5.sqlite`** (D-14, D-48): the `threads` table (the columns of Codex's own table that a
reader might use: `id`, `rollout_path`, `created_at`, `updated_at`, `source`, `cwd`, `title`,
`name`, `first_user_message`, `archived`, `archived_at`, `git_branch`, `git_origin_url`, `model`,
`cli_version`, `thread_source`, `agent_nickname`, `agent_role`, `agent_path`, `tokens_used`, …) and
`thread_spawn_edges` (`parent_thread_id`, `child_thread_id`, `status`). It is a stale cache on
purpose: `rollout_path` names the plain `.jsonl` file in the store where Codex wrote it, even when
the file is now compressed, as Codex's own cache does; `cx-vscode` has no `name` yet although the
session index has one; the ghost thread has no rollout; `cx-compact` and `cx-2025` are missing.
Readers must work with the file absent, stale or unreadable.

## Privacy check

`grep -rn "$(whoami)" fixtures/` must print nothing. The corpus was checked that way when it was
built, and `build.ts` warns if the user name of whoever regenerates it appears in any output.
Contributed fixtures must be synthetic in the same way (D-98).
