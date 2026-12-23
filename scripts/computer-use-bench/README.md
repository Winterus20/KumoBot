# Computer-use benchmark (Phase 0 measurement)

Repeatable task set plus a metric collector for the computer-use track. The
point is a **conditional** number: success, steps, wall time and tokens for the
same task set, under a stated step budget, comparable across phases.

Nothing here runs a model unless `-Live` is passed explicitly. The dry run is
the CI-safe path and never proves capability.

## Files

| Path | Role |
|---|---|
| `../computer-use-bench.ps1` | runner: executes tasks, writes the report |
| `../computer-use-tasks.json` | 14 tasks: 9 short (15 steps) + 5 long (50 steps) |
| `report.schema.json` | fixed report shape (JSON Schema 2020-12) |
| `validate-report.ps1` | dependency-free shape check for a written report |

## Commands

```powershell
# CI-safe dry run (deterministic; no auth, no model, no HTTP)
pwsh -File scripts/computer-use-bench.ps1 -DryRun

# task-set validation only
pwsh -File scripts/computer-use-bench.ps1 -ValidateOnly

# delta against a baseline (success, steps, wall per task and overall)
pwsh -File scripts/computer-use-bench.ps1 -DryRun -Compare target/computer-bench/bench-<stamp>.json

# repeats: one seed stops being one seed
pwsh -File scripts/computer-use-bench.ps1 -DryRun -Repeat 3

# report shape check (no JSON-Schema engine required)
pwsh -File scripts/computer-use-bench/validate-report.ps1 -Path <report.json> -Tasks scripts/computer-use-tasks.json

# live (local kumod only; requires a running bot + started computer session)
pwsh -File scripts/computer-use-bench.ps1 -Live -BotId <bot id>
```

Default output: `target/computer-bench/bench-<yyyyMMdd-HHmmss>.json`.

## Report format

- `"format": "kumo-computer-bench/v1"`, plus `generated_at`, `mode`
  (`dry-run`/`live`), `dry_run`, `evidence`, `host` (incl. monitor geometry and
  git head), `source` (task file + budgets), `summary`, `runs`.
- Per run: `success` (bool), `verdict` (`pass`/`partial`/`fail`), `steps`,
  `turns`, `tool_calls`, `wall_ms`, `tokens` (proto `TurnUsageDto` names),
  `error` (`{type, detail}` or null), `checkpoints` (partial grading),
  `manual_verify` (the visual criterion) and `repeat`/`seed`.
- `-Compare` adds a `compare` block with per task and overall deltas
  (`d-* = new - baseline`).

## Honesty rules baked into the tool

- **Step and wall budgets are per class and reported separately.** A blended
  score would hide that short focused tasks are cheap and strong while long
  multi-application work is weak and expensive.
- **Dry-run numbers are synthetic.** Runs carry
  `"success_source": "dry_run_synthetic"` and the console says so; they must
  never be quoted as a model result.
- **Live success is a completion proxy** (`turn_completed_within_budget`), not
  visual verification. The report keeps the task's visible criterion in
  `manual_verify` and leaves `checkpoints[].ok` at `null` until a human grades
  them.
- **Steps come from `tool_call_start` events**, the only per-action signal
  kumod exposes today; the daemon cannot enforce a step budget, so the runner
  cancels the turn when the budget is exceeded.
- **Aborts are reports too:** a failed live preflight writes a report with
  `runs: []` and an `aborted` block (stage + type + detail) instead of
  inventing results.

## Live mode requirements

1. `kumod` running on `http://127.0.0.1:8787` (loopback is enforced).
2. A bot id (`-BotId` or `KUMO_BENCH_BOT`); the runner never creates or picks
   one silently.
3. A computer session already started for that bot: `POST .../computer/start`
   is an explicit user action (contract §1.6), so the runner refuses with a
   named reason instead of starting it.
4. Optional bearer token (`-Token` / `KUMO_BENCH_TOKEN`) when kumod sits
   behind a proxy that authenticates.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | run completed (dry run always; live when every run passed) |
| 1 | live: at least one run failed (data, not a crash) |
| 2 | usage error, invalid task set, unknown baseline format |
| 3 | live preflight failed honestly (kumod, bot, session, driver, auth) |

## Not run here

The phases that own the actual live comparison: model/auth availability, a
started computer session and a visual grading pass on the last frame per task.
