# Security and privacy

A second brain holds what you think, whom you work with and what you intend to
do. This server gives a model read and write access to all of it, so the
security model is worth stating precisely.

## What the API key can do

A WorkFlowy API key grants full read and write access to the whole account. It
has no scopes, no read-only variant and no expiry you control, and WorkFlowy
offers no way to restrict it to a subtree. Treat it as the password to your
outline.

Keep it in exactly one of these places:

- your MCP host's `env` block (`claude_desktop_config.json`, or
  `claude mcp add ... -e WORKFLOWY_API_KEY="$WORKFLOWY_API_KEY"`);
- your shell profile, exported as `WORKFLOWY_API_KEY`;
- a `.env` file in the repository directory, which git ignores.

Never put it in a skill file, a prompt, a note in WorkFlowy, a script you commit,
or a command line typed with the literal value (it lands in shell history). If
it is exposed, generate a new key in WorkFlowy → Settings → API and revoke the
old one.

The server never logs the key at any level, never echoes it, even partially,
and never includes it in an error message. Request bodies and user content stay
out of logs unless redacted. These rules are in
[`specs/principles-security.md`](../specs/principles-security.md) and are
enforced by review and tests.

## Keeping secrets out of this repository

This repository is public. Two controls stop a credential reaching it:

1. **The pre-commit hook.** `scripts/check-staged-secrets.sh` refuses a commit
   that stages any `.env` file other than `.env.example`, that contains the
   value of your configured `WORKFLOWY_API_KEY` (read from the environment or
   `.env`, never printed), or that contains a bearer token, a private key or a
   common token format. Enable the hooks once per clone with
   `git config core.hooksPath .githooks`. Run `sh scripts/check-staged-secrets.sh --self-test`
   to see it refuse each case.
2. **`.gitignore`** excludes `.env`, `.env.*` (except `.env.example`) and the
   `dist/` artefacts other than the generic skill bundle.

Neither control can see a secret the machine does not hold and whose shape
matches no pattern, or a commit made with `--no-verify`. If you fork this
repository, also turn on GitHub secret scanning and push protection
(Settings → Code security).

## What stays on your machine, and what leaves it

Everything personal lives outside the repository: `$SECONDBRAIN_DIR` (regions,
routing rules, cached node IDs, drafts, session logs) and
`$WORKFLOWY_INDEX_PATH` (the search index). The repository ships only generic
templates and synthetic test fixtures; no real node ID belongs in it.

Three local caches can hold your whole tree: this server's search index, the
`wf` CLI's cache at `~/.workflowy/db`, and the WorkFlowy desktop app. Only the
first can withhold part of the tree. Set `WORKFLOWY_INDEX_EXCLUDE_SUBTREES` (a
comma-separated list of node IDs) or `WORKFLOWY_INDEX_EXCLUDE_SUBTREES_FILE` (a
file of them, one per line) and those subtrees, with everything beneath them,
are never written to the index on disk. `workflowy_status` reports what is
excluded and from where. The rule to apply is about replication rather than
storage: a cache that never leaves the machine can hold everything; anything
copied elsewhere, such as an index seeded into a hosted connector, must carry
the exclusions. Keep all three caches out of any backup that leaves the machine.

Tool results go to the model you are talking to. Anything Claude reads from
your outline is sent to the model provider as conversation content, under that
provider's terms. If a subtree must never reach a model, keep it out of the
tools' reach (do not ask Claude to read it) and out of the index.

## A remote connector is yours alone

Running this server behind an HTTP connector so claude.ai on the web or a phone
can reach your outline puts an endpoint on the public internet that can read
and write everything in the account. Treat it accordingly:

- It must sit behind authentication that admits only you: OAuth with your own
  identity provider or the client's own OAuth flow, never an unauthenticated
  URL and never a shared secret in the URL. An unguessable hostname is not
  access control.
- The API key lives in the hosting platform's secret store, not in the image,
  the repository or the deployment config.
- Seed its search index only from an index built with your exclusions applied.
- Do not publish the connector's address, and do not share the connector with
  anyone else; it acts as you.

The reference connector deployment is private and is not part of this
repository. [`REMOTE-CONNECTOR.md`](REMOTE-CONNECTOR.md) covers the transport
behaviour.

## Destructive operations

Deletes are irreversible through the API. `delete_node` and transaction deletes
accept `expect_name`, which refuses the delete unless the resolved node's
current name matches, so an ID a host has silently substituted cannot delete the
wrong node. `bulk_update` supports `dry_run`. Every write is recorded in the
operation log. WorkFlowy itself refuses to delete a node with native mirrors
until they are removed, and the server reports that as `has_mirrors`.

## Reporting a vulnerability

Report security issues privately through GitHub's "Report a vulnerability" on
this repository's Security tab rather than in a public issue. Include the
affected version, the steps to reproduce and what an attacker gains. Never
include your own API key or outline content in a report.
