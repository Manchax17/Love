# DateAPP agent instructions

Keep technical material needed to build, test, or operate DateAPP in Git. Keep internal coordination in `.local/`. Keep real user data and credentials out of Git and out of coordination documents.

| Class | Examples | Where it belongs |
| --- | --- | --- |
| Versioned technical material | README, general agent instructions, contributing guide, CI, issue/PR templates, API contracts, technical schemas, accepted architecture and quality checks, sanitized example configs | Repository |
| Private development material | Owner prompts, product strategy, roadmaps, future requirements, implementation plans, agent messages, handoffs, reviews, audits, research, experiments and internal reports | Local coordination workspace only |
| Sensitive information | Credentials, keys, signing files, live configuration, personal media/models, databases, backups and real user data | Approved secret store, OS credential store, or restricted encrypted storage as appropriate; never Markdown or Git |

## Before working

1. Locate the repository root with `git rev-parse --show-toplevel`. Read the optional root `AGENTS.local.md` if available. The local coordination index is `agents/README.md` within the selected workspace.
2. Use `.local/` in the worktree by default. If the operator explicitly provided `DATEAPP_LOCAL_DIR`, it points to the authorized workspace for this clone. Do not search outside the project or follow an unapproved link to find it.
3. If the private workspace is unavailable, continue only when the public contract and the explicit task establish enough context. Report the limitation, pause work that needs private decisions, and do not create a public stand-in for internal material. Builds and CI must run without the private workspace.
4. Read the code and verify checks yourself; another agent's report is evidence to follow up, not a substitute. Local instructions cannot weaken authorization, security or quality controls.

## Before staging or publishing

Stage only reviewed paths. Inspect the staged path list and diff for private content. Run `git ls-files -ci --exclude-standard` locally: any output needs private review before publishing. Never force-add ignored private files. Before staging on a different branch or worktree, confirm its ignore policy still protects the local files. If it does not, keep them in the approved workspace outside the checkout.

`DateAPP privacy checks` rejects tracked files that match ignore rules and uses a checksum-pinned Gitleaks CLI to scan available Git history. It exposes no matching content in CI logs and does not use an external scanning service. An ignored path already in Git still fails the check; ignore rules neither untrack files nor purge history. CI runs after a push reaches the hosting provider, so do not rely on it to prevent the initial disclosure.

If you find sensitive data, report its class and a safe reference without copying values. Only the owner may authorize removing tracked data, rewriting history, rotating credentials or publishing changes. Inspect both the proposed diff and the commits the branch would make reachable; a clean staged diff does not make a private ancestor safe to publish.

## Deliver one phase at a time

1. Before starting a phase, confirm that the owner approved the previous phase and that it was merged into `develop`. Update local `develop` from the verified remote, then branch from that revision.
2. Implement only the authorized phase. Preserve approved behavior and run the relevant functional, technical, security and regression checks. Inspect the intended staged paths, branch scope and reachable history before delivery. Stop on a privacy risk; do not add exceptions or remove existing data to get a green check.
3. Use Conventional Commits. When authorized and safe to publish, push the phase branch and open a pull request against `develop`. Report the branch, commit, changed paths, check results and remaining risks. Keep detailed internal evidence outside Git. Use versioned changes and public check results for remote review.
4. Stop for independent review and the owner's approval. Apply requested corrections on the same branch. Merge into `develop` only on explicit authorization; do not start the next phase without approval.

| Branch | Purpose |
| --- | --- |
| `main` | Authorized official versions |
| `develop` | Integration of approved phases |
| `feat/*` | New functionality |
| `fix/*` | Bug fixes |
| `chore/*` | Infrastructure, configuration, governance or maintenance |
| `refactor/*` | Structural changes without intentional behavior changes |
| `release/*` | Release preparation when requested |

Choose descriptive names that identify the phase and its objective. Merging into `main`, creating version tags and publishing releases each require explicit owner authorization.
