# Which tool Claude uses for what, and what WorkFlowy's API now does

There are five ways to put a model in front of a WorkFlowy outline. The method
runs on one of them, this server, and uses two of the others where they do a
job better. This page says which, records what WorkFlowy's public API has been
measured to do, and states the one routing rule that is a constraint rather
than a preference. It is current as of **4 December 2026**.

## The five surfaces

| Surface | What it is | Role in the method |
|---|---|---|
| **This server** (`mcp__workflowy__*`, `wflow-do`) | Rust MCP server and CLI over the REST API, with a search index that can withhold subtrees. | The extension. Every write the method checks, native mirrors and the mirror audit, the review sweep, calendar targets, transactions, the `$SECONDBRAIN_DIR` layer, and anything scheduled. |
| **`wf` CLI** (`workflowy-cli` 3.3.x, `wf mcp`) | Third-party, MIT, listed by WorkFlowy. Keeps a SQLite and full-text copy of the whole tree on your machine. | Standard. Lookups (full-text search with ancestor paths in under 100 ms, from the local copy, using no API allowance) and ordinary edits. |
| **WorkFlowy desktop MCP** | Built into the desktop app; drives the app's synced copy on a localhost port. | Standard, optional, while the app is open: attachments, moving your own view, advisory leases when two writers share the tree. Uses no API allowance. Cannot read or write notes. |
| **WorkFlowy AI** | Chat, AI nodes and AI actions inside the WorkFlowy app. | Outside the method; useful in the app, not reachable by Claude. |
| **A private remote connector** | This server behind an HTTP transport you host yourself. | The only way in from claude.ai on the web or a phone, or from a scheduled cloud job. Yours alone; see [`SECURITY.md`](SECURITY.md). |

WorkFlowy publishes no remote MCP server of its own. Every official MCP route
is local to a machine running the desktop app.

## The recommended setup

Wire in this server and `wf mcp` side by side. Add the desktop MCP if you keep
the app open and want attachments. Add a connector only if you need the phone
or a cloud schedule. The wflow skill then tells Claude which to use for each
step, by the table below.

## Standard tools or this server, task by task

WorkFlowy's standard tools are the `wf` CLI (listed by WorkFlowy) and the MCP built into the desktop app. This server is the extension: it adds what the method needs and WorkFlowy does not offer. Use a standard tool wherever it does the job, and this server where the method depends on something only it does.

| Task | Use | Why |
|---|---|---|
| Find a node by text, read a node and its children, list todos or tags | `wf` (standard) | local copy, answers in under 100 ms, costs no API allowance, gives each hit's ancestor path |
| An ordinary edit: add one item or a todo, rename, complete, move, add to `today` or the inbox | `wf` (standard) | WorkFlowy's own write path and targets; the method adds nothing to it |
| Attachments, moving your own view, leases when two writers share a node | desktop MCP (standard), while the app is open | the only surface that has them |
| Write a claim or a source cluster with its `Source:` line; any distillation or synthesis write | this server | reads and writes notes live, lands nested content in order, reports typed errors |
| Create, remove or audit a mirror | this server (`create_mirror`, `remove_mirror`, `audit_mirrors`) | native mirrors with the `has_mirrors` guard, the convention for region-specific tags, the drift audit |
| Several writes that must all land or none; any delete | this server (`transaction`; `delete_node` with `expect_name`) | rollback; a name check that refuses to delete the wrong node |
| A bulk change across many nodes (retag, complete, delete by filter) | this server (`bulk_update`, `bulk_tag`, with `dry_run`) | preview before writing; whole-tag matching |
| Weekly pass, what was created this week, the review sweep | this server (`created_since`, `daily_review`, `review`) | not offered by WorkFlowy |
| Read back your own write | this server (`get_node`, `read_batch`) | live; refreshing `wf` costs a whole-tree export |
| Scheduled or headless jobs | `wflow-do` (this server's CLI) | no MCP host needed; non-zero exit on failure |
| From a phone, claude.ai on the web, or a cloud schedule | your private connector | the only way in from there |

A search-and-replace across nodes is the two halves of this table: find with `wf`, then edit with `wf` when each edit stands alone, or with `transaction` when they must all land together.

Two cautions apply to `wf`. It answers from a local copy, so after a write made
elsewhere in the last few minutes pass `--live` for that one query rather than
trusting the copy. And a refresh (`wf cache:sync`) re-exports the whole tree,
which WorkFlowy allows about once a minute: never sync in a loop, and never
sync to check a write you have just made.

## Which model does the work

The skill keeps the expensive models for the steps that need them. Mechanical
work (searching, listing, renaming, search-and-replace, retagging, read-back
checks) runs on Haiku; routine judgement the user confirms anyway (proposing a
region for an inbox item, assembling the day's plan) runs on Sonnet; insight
(distilling a source into claims, synthesis, tracing a line of thinking across
the outline) runs on Opus, or on Fable when the user asks for it. In Claude
Code the skill applies this by handing multi-call mechanical work to a Haiku
worker and, when the session runs on a smaller model, handing the insight step
to an Opus worker. A single lookup runs inline, since starting a worker costs
more than it saves. On claude.ai, where there are no workers, the
conversation's model does everything.

## What WorkFlowy's API does, measured

Each fact below was measured against the production API with scratch nodes that
were deleted afterwards. The server relies on all of them.

**`position` orders writes; `priority` is ignored** (measured 4 December 2026).
Three children created with `position` 0, 1, 2 read back A, B, C, and the same
with `position: "bottom"`. Created with `priority` 0, 1, 2 they read back C, B,
A, exactly as with no field at all: WorkFlowy places a new node at the head and
discards `priority`, which its API reference does not document. A move within
the same parent honours `position` too: moving D to position 1 under A, B, C, D
gave A, D, B, C. Before 3.0 this server sent `priority`, which is why ordered
content read back reversed and why the skills told callers to reverse their
input. Since 3.0 it sends `position`, and that workaround is retired. Reading
order remains ascending `priority`, which every listing here is sorted by.

**Native mirrors work on production** (measured 4 December 2026).
`POST /nodes/{id}/mirror` returns `{item_id, origin_id}`. Reading the mirror,
by `GET /nodes/{id}` or in its parent's listing, returns the canonical's name
and `data.mirror.origin_id`; the canonical's own reads carry
`data.mirror.mirror_ids`. An edit made through the mirror changes the canonical.
`DELETE /nodes/{id}/mirror` removes the mirror and leaves the canonical. And
`DELETE /nodes/{id}` on any subtree that contains a node with mirrors fails with
`400 "Cannot delete a node that has mirrors"`. On 12 September a production read
returned an empty name and no mirror data, which is why the method kept its
`mirror_of:` convention; that is no longer true, and native mirrors are the
default from 3.0.

**Calendar targets resolve and create date nodes** (measured 12 September 2026).
A create may pass `inbox`, `today`, `tomorrow`, `next_week`, `calendar`, or a
literal `YYYY`, `YYYY-MM` or `YYYY-MM-DD` as its parent, and WorkFlowy creates
any missing year, month and day nodes in its own calendar, with the same IDs
the app derives. A read through a target resolves an existing date node and
creates nothing. Mirrors are the exception: their parent must be a full ID.

**Completion has its own endpoints** (measured 14 September 2026). `POST
/nodes/{id}/complete` and `/uncomplete` set completion; a `completed` field sent
to the generic update endpoint is accepted and ignored. The server reads the
node back to confirm the change took.

**Names are parsed as markdown on every write.** Bold, italic and links become
HTML; a `# `, `## `, `- [ ] ` or `> ` prefix sets the node's layout and is
removed; `[YYYY-MM-DD]` becomes a date. Single `*`, `_`, `#tags` and `@mentions`
are left alone. The server renders stored HTML back to plain text on read.

**Rate limits.** Every surface except the desktop MCP shares one API allowance
per account. Responses carry `X-RateLimit-Limit`, `-Remaining`, `-Used`,
`-Reset` and `-Resource` headers, and the whole-tree export is limited to about
one request a minute. The server backs off on a 429 and reports `rate_limited`
with the seconds to wait.

**Known upstream defect** (reported by WorkFlowy users, 12 November 2026, still
open on 3 December): the REST API returns 404 "Parent item not found" for reads
and writes inside a node shared into your account from another account. Every
REST surface is affected, this server and `wf` included. Keep second-brain
material in nodes you own.

## Mirrors in the method

A mirror lets one claim appear in several regions while living in one. A native
mirror is the same node shown twice, so it cannot drift, an edit anywhere is an
edit to the canonical, and WorkFlowy will not let the canonical be deleted from
under it. Those three properties were exactly what the `mirror_of:` convention
approximated with markers and an audit, which is why `create_mirror` makes a
native mirror by default from 3.0.

One property of the convention has no native equivalent. A convention mirror is
a separate node, so it can carry the tags of the region it sits in while its
canonical carries another region's. A native mirror carries the canonical's tags
everywhere it appears. If your regions depend on region-specific tags on
mirrored claims, create those mirrors with `native: false`; the audit handles
both kinds.

`audit_mirrors` still earns its place. It counts native mirrors and reports the
convention mirrors whose wording has drifted, whose canonical has gone or whose
canonical lacks its marker. The question it leaves to you is the one the method
cares about most: whether a mirrored claim is a real contribution to the region
it appears in, or a passing mention that should not have been mirrored.

## The routing rule that is a constraint

All surfaces except the desktop MCP draw on one API allowance, so every extra
live client divides it. On a machine that can run this server, never route its
traffic through a remote connector: that spends the allowance the phone and any
cloud schedule depend on, and a fall-through from local to connector is a sign
the local server needs restarting.

A cloud schedule and a phone have no desktop app, no `wf` binary and no
filesystem. For them a connector is the only way in, so its tool set must stay
complete however good the local tools become, and a scheduled job must never be
moved onto a local-only tool. It would fail unattended, and a run that produces
nothing looks the same as a quiet day.

## Measuring which surface carries the work

Set `WORKFLOWY_USAGE_LOG_DIR` and every MCP call and every `wflow-do` invocation
appends one JSON line recording the time, the surface, the tool, the outcome,
the duration and, on failure, the cause. Counting those lines is the only
reliable way to know which surface your work actually runs on, and the only way
this page stays accurate as the native tools change.

## Where the detail lives

[`SERVER.md`](SERVER.md) is the tool reference, the environment variables, the
`wflow-do` CLI and the reliability contracts. [`REMOTE-CONNECTOR.md`](REMOTE-CONNECTOR.md)
covers the transport. The history of how these conclusions were reached,
including the 2026-09-05 proposal on what stays in this repository, is in
[`proposals/`](proposals/).
