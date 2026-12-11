"""Unit tests for scripts/ci/prune_caches.py (stdlib unittest, no network).

Run from the repo root, e.g.:
  python3 scripts/ci/test_prune_caches.py
"""

import os
import sys
import unittest
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import prune_caches

NOW = datetime(2026, 12, 11, 12, 0, tzinfo=timezone.utc)


def make(cache_id, key, days_ago, size_mb=100):
    ts = (NOW - timedelta(days=days_ago)).strftime("%Y-%m-%dT%H:%M:%SZ")
    return {
        "id": cache_id,
        "key": key,
        "last_accessed_at": ts,
        "created_at": ts,
        "size_in_bytes": int(size_mb * 1048576),
    }


def rust_key(job, tag):
    return f"v0-rust-{job}-Linux-x64-{tag}-deadbeef"


class PlanDeletionsTests(unittest.TestCase):
    def ids(self, caches, **kwargs):
        return {c["id"] for c, _ in prune_caches.plan_deletions(caches, NOW, **kwargs)}

    def test_keeps_newest_one_per_family(self):
        # Workspace snapshots are multi-GB; keeping two per family
        # can exhaust the 10 GB repo cache on its own.
        caches = [
            make(1, rust_key("workspace", "new"), 0.1),
            make(2, rust_key("workspace", "mid"), 2),
            make(3, rust_key("workspace", "old"), 3),
        ]
        self.assertEqual(self.ids(caches), {2, 3})

    def test_recent_superseded_is_protected(self):
        # Outside the newest two but accessed 1 hour ago: never delete.
        caches = [
            make(1, rust_key("workspace", "new"), 0.01),
            make(2, rust_key("workspace", "mid"), 0.02),
            make(3, rust_key("workspace", "fresh"), 0.04),
        ]
        self.assertEqual(self.ids(caches), set())

    def test_families_are_independent(self):
        caches = [
            make(1, rust_key("clippy", "new"), 0.1),
            make(2, rust_key("clippy", "old"), 2),
            make(3, rust_key("wasm32-wasm", "new"), 0.1),
            make(4, rust_key("wasm32-wasm", "old"), 2),
        ]
        # Each family keeps only its newest entry; the 2-day-old
        # ones are superseded (but below the 7-day age sweep).
        self.assertEqual(self.ids(caches), {2, 4})

    def test_age_sweep_rust(self):
        caches = [
            make(1, rust_key("workspace", "week"), 8),
            make(2, rust_key("workspace", "mid"), 2),
            make(3, rust_key("workspace", "fresh"), 0.1),
        ]
        # The newest (0.1d) is kept; the 2-day and 8-day entries are
        # both superseded snapshots past the one-day grace.
        self.assertEqual(self.ids(caches), {1, 2})

    def test_sccache_longer_retention(self):
        caches = [
            make(1, "sccache/a/b/shard1", 10),
            make(2, "sccache/a/b/shard2", 15),
        ]
        self.assertEqual(self.ids(caches), {2})

    def test_other_families_age_sweep(self):
        caches = [make(1, "some-other-cache", 8)]
        self.assertEqual(self.ids(caches), {1})

    def test_empty(self):
        self.assertEqual(self.ids([]), set())

    def test_family_names(self):
        self.assertEqual(prune_caches.cache_family(rust_key("workspace", "x")),
                         "workspace")
        self.assertEqual(prune_caches.cache_family(rust_key("wasm32-wasm", "x")),
                         "wasm32")
        self.assertEqual(prune_caches.cache_family("sccache/a/b"), "sccache")


if __name__ == "__main__":
    unittest.main()
