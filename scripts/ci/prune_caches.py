#!/usr/bin/env python3
"""Prune unused GitHub Actions caches (repo limit: 10 GB, LRU-evicted).

GitHub keeps old cache entries when a key component changes (rustc
version, env hash from Cargo.lock/RUSTFLAGS, job id), so superseded
snapshots linger until the 10 GB LRU eviction or the 7-day no-access
sweep. This housekeeping script deletes, per cache family:

* rust-cache families (``v0-rust-<job>-...``): every entry beyond the
  newest ``keep_per_family`` by last access, provided it was not
  accessed within the last day (superseded env-hash snapshots);
* any rust-cache entry not accessed for ``max_unused_days`` (7);
* sccache shard entries (``sccache/...``) not accessed for
  ``sccache_max_unused_days`` (14) — content-addressed shards are
  kept longer because a hit on any of them saves a compile.

Entries accessed within the last day are never deleted. The pure
core (:func:`plan_deletions`) takes cache dicts plus a "now"
timestamp, so unit tests need no network. The CLI lists caches via
the REST API and, with ``--apply``, deletes the planned ones.

Usage:
  GITHUB_TOKEN=... python3 scripts/ci/prune_caches.py [--apply] \
      [--repo OWNER/REPO]
"""

import argparse
import json
import os
import sys
import urllib.request
from datetime import datetime, timezone

API_ROOT = "https://api.github.com"


def parse_ts(value):
    """Parse an ISO-8601 UTC timestamp ('...Z') to an aware datetime."""
    text = str(value).strip()
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    parsed = datetime.fromisoformat(text)
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed


def cache_family(key):
    """Coarse family of a cache key for keep-newest-N grouping."""
    if key.startswith("sccache/"):
        return "sccache"
    if key.startswith("v0-rust-"):
        parts = key.split("-")
        return parts[2] if len(parts) > 2 else "rust"
    return key.split("/")[0].split("-")[0]


def plan_deletions(caches, now, *, keep_per_family=1, max_unused_days=7,
                   sccache_max_unused_days=14, min_age_hours=24):
    """Return [(cache, reason), ...] to delete. Pure; no I/O."""
    if now.tzinfo is None:
        now = now.replace(tzinfo=timezone.utc)

    def accessed(cache):
        return parse_ts(cache["last_accessed_at"])

    planned = {}  # id -> (cache, reason)

    # Per-family superseded snapshots (rust-cache only): keep the
    # newest few by last access; older ones are previous env hashes.
    families = {}
    for cache in caches:
        if cache["key"].startswith("v0-rust-"):
            families.setdefault(cache_family(cache["key"]), []).append(cache)
    for family, entries in families.items():
        ordered = sorted(entries, key=accessed, reverse=True)
        for cache in ordered[keep_per_family:]:
            age_hours = (now - accessed(cache)).total_seconds() / 3600
            if age_hours >= min_age_hours:
                planned[cache["id"]] = (
                    cache, f"superseded {family} snapshot beyond newest {keep_per_family}")

    # Age-based sweep for everything that remains.
    for cache in caches:
        if cache["id"] in planned:
            continue
        days = sccache_max_unused_days if cache_family(cache["key"]) == "sccache" \
            else max_unused_days
        if (now - accessed(cache)).total_seconds() >= days * 86400:
            planned[cache["id"]] = (
                cache, f"not accessed for {days}+ days ({cache_family(cache['key'])})")

    return list(planned.values())


# ---------------------------------------------------------------------------
# REST API plumbing (stdlib only)
# ---------------------------------------------------------------------------

def _api(token, method, path):
    req = urllib.request.Request(
        API_ROOT + path, method=method,
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {token}",
            "X-GitHub-Api-Version": "2022-11-28",
        })
    with urllib.request.urlopen(req) as resp:  # noqa: S310 (fixed API host)
        body = resp.read().decode("utf-8")
        return json.loads(body) if body else {}


def list_caches(token, repo):
    caches = []
    page = 1
    while True:
        data = _api(token, "GET",
                    f"/repos/{repo}/actions/caches?per_page=100&page={page}")
        batch = data.get("actions_caches", [])
        caches.extend(batch)
        if len(batch) < 100:
            return caches
        page += 1


def delete_cache(token, repo, cache_id):
    _api(token, "DELETE", f"/repos/{repo}/actions/caches/{cache_id}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", ""),
                        help="OWNER/REPO (default: GITHUB_REPOSITORY env)")
    parser.add_argument("--apply", action="store_true",
                        help="actually delete (default: dry-run, print plan)")
    parser.add_argument("--keep-per-family", type=int, default=1)
    parser.add_argument("--max-unused-days", type=int, default=7)
    parser.add_argument("--sccache-max-unused-days", type=int, default=14)
    args = parser.parse_args(argv)

    if not args.repo:
        parser.error("--repo or GITHUB_REPOSITORY is required")
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN") or ""
    if not token:
        parser.error("GITHUB_TOKEN (or GH_TOKEN) env var is required")

    caches = list_caches(token, args.repo)
    now = datetime.now(timezone.utc)
    deletions = plan_deletions(
        caches, now,
        keep_per_family=args.keep_per_family,
        max_unused_days=args.max_unused_days,
        sccache_max_unused_days=args.sccache_max_unused_days,
    )
    total_mb = sum(c["size_in_bytes"] for c in caches) / 1048576
    planned_mb = sum(c["size_in_bytes"] for c, _ in deletions) / 1048576
    print(f"caches: {len(caches)} ({total_mb:.0f} MB); planned deletions: "
          f"{len(deletions)} ({planned_mb:.0f} MB)"
          f"{'' if args.apply else ' [dry-run]'}")
    for cache, reason in deletions:
        print(f"  delete id={cache['id']} {cache['size_in_bytes'] / 1048576:.1f} MB "
              f"last={cache['last_accessed_at']} key={cache['key'][:60]} ({reason})")
        if args.apply:
            delete_cache(token, args.repo, cache["id"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
