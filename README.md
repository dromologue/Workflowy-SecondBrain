# A claim-based second brain in WorkFlowy, run through Claude

**A method for building a second brain out of claims rather than clippings, and
the MCP server and skill that let Claude run it on your WorkFlowy outline.**

Most note systems accumulate. This one is built to compound. You divide your
thinking into a small set of durable **regions**, and you admit nothing into
them that is not a **claim** you could argue with or an **action** someone will
take. "Team structure constrains architecture more reliably than the reverse"
is a claim. "Conway's Law and team topologies" is a container you have to open
before it tells you anything. Everything in this repository exists to make that
distinction cheap enough to hold to every day.

You hold to it by talking to Claude. Claude reads and writes your outline
through the Model Context Protocol (MCP), and a skill file tells it how the
method works: where a claim belongs, when a source has been read properly, what
counts as a mirror, how a weekly review runs. You say *"distil this article"*
and get back a routing table of claims and destination regions to confirm
before anything is written. You say *"capture this as a task under client work,
due Friday"* and it lands in the right region, dated. You ask *"what do I have
on organisational design?"* and the answer is assembled from your own claims,
with links to each.

**[Read the method first](docs/METHOD.md).** It applies to any outliner and
stands without this software. The software is how it runs every day without
you having to remember the rules.

---

## The method in three commitments

[`docs/METHOD.md`](docs/METHOD.md) is the full account, with worked examples
and the rules a real change record supports. In brief:

**Divide the space before you fill it.** Regions come in three kinds:
*conceptual* regions naming the activities of your practice ("how we build",
"how we decide"), *theme* regions for what cuts across them, and *life*
regions for everything outside the practice. Name them as activities rather
than subjects, keep them few enough to recite, and write the list down so that
routing is a decision made once.

**Admit only claims and actions.** A claim states something you could disagree
with. An action names an owner and a date. Everything else is raw material and
belongs in an inbox until someone turns it into one of the two or drops it. A
source you cannot reduce to a claim is a source you have not finished reading.

**One claim, one home.** A claim that bears on several regions lives in one
region as the canonical and appears in the others as mirrors of it. WorkFlowy
now supports this natively: a mirror is the same node shown in a second place,
so it cannot drift from its canonical, and WorkFlowy refuses to delete a
canonical that still has mirrors.

---

## What working with it looks like

Five things you will do most, each one sentence to Claude.

**Distilling a source.** Claude reads the source, proposes the claims it
supports, the region each belongs in, which ones deserve a mirror elsewhere,
and what already in your outline covers the same ground. You confirm or edit
the routing; only then does it write. The confirmation step is the method, not
a formality: it is where you refuse the claims that are really labels.

**Capturing an action.** Claude offers the owner, the date and the region
before it writes, then writes it as a native WorkFlowy todo.

**Journalling.** Claude writes under WorkFlowy's own calendar (`today`, or any
date), so entries land in the same date nodes the WorkFlowy app creates.

**The weekly pass.** Claude reports what arrived in the week, what is still
sitting unfiled in the inbox, and which claims were added, then works through
the inbox with you, turning raw material into claims and actions or dropping it.

**Auditing the structure.** Claude checks every mirror and reports the ones
that need a decision: a mirror made the older way whose wording has drifted
from its canonical, or one whose canonical has gone. The review sweep asks the
harder question of whether the tree still meets its own standard.

---

## How it runs

Three pieces, each with one job.

| Piece | Job | Where it lives |
|---|---|---|
| **The wflow skill** | Carries the method as instructions Claude follows: the workflows, the distillation standard, the mirror and routing rules. | [`templates/skills/wflow/SKILL.md`](templates/skills/wflow/SKILL.md), installed into your Claude host. |
| **This MCP server** | Gives Claude the tools the method needs: reads and ordered writes, native mirrors and the mirror audit, the second-brain review, calendar targets, transactions with rollback, and typed errors that say what went wrong. Also ships as `wflow-do`, a CLI with the same tools for scripts and scheduled jobs. | `src/`, built with `cargo build --release`. |
| **Your private directory** | Holds what is yours: your regions and routing rules, cached node IDs, drafts and session logs. | Any path you choose, named by `$SECONDBRAIN_DIR`. Never in this repository. |

WorkFlowy's own tools complement this server rather than compete with it, and
the recommended setup uses them. The rule is simple: **use WorkFlowy's standard
tools wherever they do the job, and this server where the method needs
something only it does.** The [`wf` CLI](https://github.com/rodolfo-terriquez/workflowy-cli)
keeps a full-text copy of your tree on your machine, answers searches in
milliseconds without using your API allowance, and handles ordinary edits:
adding a todo, renaming, completing, moving. The MCP built into the WorkFlowy
desktop app is the only route to attachments and to moving your own view. This
server takes the writes the method checks (claims with their sources, mirrors,
transactions, deletes, bulk changes) and the reviews WorkFlowy does not offer.
[`docs/SURFACES.md`](docs/SURFACES.md) has the task-by-task table, and the
skill follows it.

The skill also picks the model for each step: the smallest model for
mechanical work such as searching and search-and-replace, and Opus (or Fable,
when you ask for it) only for the steps that need insight, such as distilling a
source or tracing your thinking across the outline.

To use the method from claude.ai on the web or a phone, you can run this same
server behind an HTTP connector you host yourself. That deployment is yours
alone and should stay private; [`docs/REMOTE-CONNECTOR.md`](docs/REMOTE-CONNECTOR.md)
covers how to keep it that way.

---

## Built on WorkFlowy's standard features

Where WorkFlowy's public API does something, this server uses it rather than
working around it. Each behaviour below was measured against the production API
before it was relied on; [`docs/SURFACES.md`](docs/SURFACES.md) records the
measurements and their dates.

**Native mirrors.** `create_mirror` makes a real WorkFlowy mirror by default.
Reads return the mirror's link to its canonical (`data.mirror.origin_id`) and
the canonical's list of mirrors (`data.mirror.mirror_ids`), so Claude can see
the structure without any marker of its own. The older convention, a copy
carrying a `mirror_of:` note, is still available with `native: false` for the
one case native mirrors cannot serve: a mirror that needs different tags from
its canonical.

**Ordered writes.** Every create and move sends WorkFlowy's documented
`position` field, so a block of content lands in the order it was written.
Earlier versions sent an undocumented field that WorkFlowy discarded, which is
why content used to arrive reversed.

**Calendar targets.** Anywhere a parent is expected you can pass `today`,
`tomorrow`, `next_week`, `inbox`, or a date such as `2027-03-09`, and WorkFlowy
creates any missing year, month and day nodes in its own calendar.

**Layouts, completion and bulk export.** Headings, todos, quotes and code
blocks are set with `layout_mode`; completion uses the dedicated endpoints and
is read back to confirm it took; whole-tree questions use the single bulk
export rather than walking the tree.

What WorkFlowy does not offer, and this server adds, is what the method needs:
the mirror audit, the review sweep, transactions with rollback, a search index
that can withhold private subtrees, and the private-directory layer.

---

## Getting started

Write your regions down first; the install asks for them, and
[`docs/METHOD.md`](docs/METHOD.md) explains how to arrive at a set worth
keeping. Then hand [`BOOTSTRAP.md`](BOOTSTRAP.md) to Claude. It builds the
server, wires it into your host, creates your private directory, caches your
structural node IDs (inbox, tasks, journal, reading list), installs the wflow
skill and verifies the whole chain. About ten minutes. The long-form
walkthrough, including multi-surface setups and troubleshooting, is
[`docs/SETUP.md`](docs/SETUP.md).

### The bare server, by hand

You need Rust 1.75 or later, a WorkFlowy API key (WorkFlowy → Settings → API),
and an MCP host such as Claude Code or Claude Desktop.

```bash
git clone https://github.com/dromologue/Workflowy-SecondBrain.git ~/code/workflowy-mcp-server
cd ~/code/workflowy-mcp-server
cargo build --release
```

Give the server your key through the host's `env` block rather than a file in
the repository:

- **Claude Code:** with the key exported in your shell profile,
  `claude mcp add workflowy -e WORKFLOWY_API_KEY="$WORKFLOWY_API_KEY" -- $(pwd)/target/release/workflowy-mcp-server`
  (referencing the variable keeps the key out of your shell history)
- **Claude Desktop:** add an entry to `claude_desktop_config.json` with
  `command` set to the binary and `env.WORKFLOWY_API_KEY` set to your key. See
  [`BOOTSTRAP.md`](BOOTSTRAP.md) for the JSON.

Verify by asking Claude to call `workflowy_status`: you want `status: "ok"`,
`api_reachable: true` and `authenticated: true`. Then try *"list what is due
this week"* or *"add 'read the Weick paper' to today"*.

### Upgrading from 2.x

Version 3.0 changes two behaviours a caller may depend on.

**Content now lands in the order written.** `insert_content`, `batch_create_nodes`
and every other create send `position`, and `insert_content` appends after any
existing children by default (`position: "top"` puts the block at the head,
still in order). If a script or prompt of yours reversed content before
inserting it to compensate for the old behaviour, remove that step, or the
content will now arrive backwards.

**`create_mirror` makes a native mirror by default.** Pass `native: false` to
keep the `mirror_of:` convention. Existing convention mirrors are unaffected and
the audit still checks them. Deleting a canonical that has native mirrors is
refused by WorkFlowy until the mirrors are removed (`remove_mirror`), and the
server reports that as `has_mirrors` with the recovery named.

---

## Security and privacy

Your API key gives full read and write access to your whole outline. Keep it in
your MCP host's `env` block, your shell profile, or a `.env` file that git
ignores; never in a file you commit. The repository's pre-commit hook refuses a
commit that stages an env file, your configured key, or a token-shaped string.
Enable it once per clone:

```bash
git config core.hooksPath .githooks
```

Everything personal lives outside the repository, at `$SECONDBRAIN_DIR` and
`$WORKFLOWY_INDEX_PATH`. The search index can exclude subtrees
(`WORKFLOWY_INDEX_EXCLUDE_SUBTREES`), which matters whenever the index is copied
anywhere, such as to a self-hosted connector. A remote connector exposes your
outline to the internet and must sit behind authentication that admits only
you. [`docs/SECURITY.md`](docs/SECURITY.md) has the full model and how to report
a vulnerability.

---

## What ships in this repository

```text
Workflowy-SecondBrain/
│
│  THE METHOD  (read in this order)
├── docs/METHOD.md            ← regions, claims, actions, mirrors
├── templates/skills/wflow/   ← the method as instructions Claude follows
├── templates/secondbrain/    ← skeleton copied to $SECONDBRAIN_DIR
├── README.md                 ← this file
│
│  RUNNING IT
├── BOOTSTRAP.md              ← install script to hand to Claude
├── docs/SETUP.md             ← long-form setup walkthrough
├── docs/SURFACES.md          ← which tool Claude uses for what, and the API facts
├── docs/SECURITY.md          ← keys, privacy, connectors, reporting
│
│  THE SOFTWARE
├── docs/SERVER.md            ← tool reference, environment, CLI, reliability
├── docs/REMOTE-CONNECTOR.md  ← running a private connector for claude.ai
├── specs/                    ← behavioural spec, principles, traceability
├── dist/wflow.skill.zip      ← the skill, packaged for upload to claude.ai
└── src/                      ← the MCP server and the wflow-do CLI
```

| File you will create | Lives at | What it holds |
|------|----------|---------------|
| `workflowy_node_links.md` | `$SECONDBRAIN_DIR/memory/` | Cached IDs for your structural nodes (inbox, tasks, reading list) and the triage-sources table. |
| `distillation_taxonomy.md` | `$SECONDBRAIN_DIR/memory/` | Your regions, themes and routing rules. |
| `name_index.json` | `$WORKFLOWY_INDEX_PATH` | The server's search index. Rebuilt on a schedule with `wflow-do reindex --full-export`. |
| `drafts/`, `session-logs/`, `briefs/` | `$SECONDBRAIN_DIR/` | Work in progress, per-session logs, handover notes. |

## Licence

MIT
