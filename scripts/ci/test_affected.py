"""Unit tests for scripts/ci/affected.py (stdlib unittest, no git needed).

Run from the repo root, e.g.:
  python3 -m unittest discover -s scripts/ci -v
  python3 scripts/ci/test_affected.py
"""

import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import affected


# Synthetic graph mirroring the real workspace shape:
#   kumo-proto <- kumo-store <- kumo-server <- kumod
#   kumo-proto <- kumo-client <- kumo-rune (apps/, wasm relevant)
#   kumo-proto <- kumo-hooks   (leaf: nothing depends on it)
CRATE_DIRS = {
    "kumo-proto": "crates/kumo-proto",
    "kumo-store": "crates/kumo-store",
    "kumo-server": "crates/kumo-server",
    "kumo-client": "crates/kumo-client",
    "kumo-hooks": "crates/kumo-hooks",
    "kumod": "crates/kumod",
    "kumo-rune": "apps/kumo-rune",
}
DEP_MAP = {
    "kumo-proto": set(),
    "kumo-store": {"kumo-proto"},
    "kumo-server": {"kumo-proto", "kumo-store"},
    "kumo-client": {"kumo-proto"},
    "kumo-hooks": {"kumo-proto"},
    "kumod": {"kumo-proto", "kumo-server"},
    "kumo-rune": {"kumo-proto", "kumo-client"},
}
ORDER = ["kumo-proto", "kumo-store", "kumo-server", "kumo-client",
         "kumo-hooks", "kumod", "kumo-rune"]


def compute(paths, **kwargs):
    kwargs.setdefault("workspace_order", ORDER)
    return affected.compute_affected(paths, CRATE_DIRS, DEP_MAP, **kwargs)


class ComputeAffectedTests(unittest.TestCase):
    def test_proto_change_fans_out_to_all_dependents(self):
        result = compute(["crates/kumo-proto/src/lib.rs"])
        self.assertEqual(
            result["crates"],
            ["kumo-proto", "kumo-store", "kumo-server", "kumo-client",
             "kumo-hooks", "kumod", "kumo-rune"],
        )
        self.assertFalse(result["full"])
        self.assertTrue(result["drift"])
        self.assertTrue(result["wasm"])

    def test_leaf_crate_change_stays_narrow(self):
        result = compute(["crates/kumo-hooks/src/lib.rs"])
        self.assertEqual(result["crates"], ["kumo-hooks"])
        self.assertFalse(result["full"])
        self.assertFalse(result["drift"])
        self.assertFalse(result["wasm"])

    def test_mid_graph_change_includes_transitive_dependents_only(self):
        # kumo-store is used by kumo-server, which is used by kumod;
        # kumo-proto itself must not be re-tested as "affected" here.
        result = compute(["crates/kumo-store/src/lib.rs"])
        self.assertEqual(result["crates"], ["kumo-store", "kumo-server", "kumod"])
        self.assertFalse(result["drift"])
        self.assertFalse(result["wasm"])

    def test_rune_change_sets_wasm(self):
        result = compute(["apps/kumo-rune/src/main.rs"])
        self.assertEqual(result["crates"], ["kumo-rune"])
        self.assertTrue(result["wasm"])
        self.assertFalse(result["drift"])

    def test_client_change_sets_wasm_and_fans_out_to_rune(self):
        result = compute(["crates/kumo-client/src/api.rs"])
        self.assertEqual(result["crates"], ["kumo-client", "kumo-rune"])
        self.assertTrue(result["wasm"])
        self.assertFalse(result["drift"])

    def test_root_cargo_toml_forces_full(self):
        result = compute(["Cargo.toml"])
        self.assertTrue(result["full"])
        self.assertEqual(result["crates"], ORDER)
        self.assertTrue(result["drift"])
        self.assertTrue(result["wasm"])

    def test_full_trigger_files(self):
        for path in ("Cargo.lock", ".cargo/config.toml", ".github/workflows/ci.yml"):
            with self.subTest(path=path):
                result = compute([path])
                self.assertTrue(result["full"])
                self.assertEqual(result["crates"], ORDER)

    def test_member_manifest_change_is_not_full(self):
        result = compute(["crates/kumo-store/Cargo.toml"])
        self.assertFalse(result["full"])
        self.assertEqual(result["crates"], ["kumo-store", "kumo-server", "kumod"])

    def test_docs_only_change_is_empty_and_not_full(self):
        result = compute(["README.md", "docs/guide.md", "brain/state.md",
                          "rune-docs/00-index.md", "LICENSE"])
        self.assertEqual(result["crates"], [])
        self.assertFalse(result["full"])
        self.assertFalse(result["drift"])
        self.assertFalse(result["wasm"])

    def test_non_crate_path_outside_crates_is_ignored(self):
        result = compute(["scripts/check.ps1", "deploy/Dockerfile"])
        self.assertEqual(result["crates"], [])
        self.assertFalse(result["full"])

    def test_generated_bindings_change_counts_as_proto(self):
        result = compute(["apps/kumo-ui/src/generated/MessageDto.ts"])
        self.assertIn("kumo-proto", result["crates"])
        self.assertTrue(result["drift"])
        self.assertTrue(result["wasm"])
        self.assertFalse(result["full"])

    def test_workflow_dispatch_is_full(self):
        result = compute([], event="workflow_dispatch")
        self.assertTrue(result["full"])
        self.assertEqual(result["crates"], ORDER)

    def test_push_to_main_uses_affected_scope(self):
        # A push diff (before..after) carries the same information as
        # a PR diff, so main pushes are no longer forced full; only
        # workflow_dispatch and unproven diffs are.
        result = compute(["crates/kumo-hooks/src/lib.rs"], event="push")
        self.assertFalse(result["full"])
        self.assertEqual(result["crates"], ["kumo-hooks"])
        self.assertFalse(result["drift"])
        self.assertFalse(result["wasm"])

    def test_lockfile_change_with_consumers_stays_narrow(self):
        ext = {name: set() for name in CRATE_DIRS}
        ext["kumo-store"] = {"serde"}
        ext["kumo-server"] = {"serde"}
        result = compute(["Cargo.lock"], ext_dep_map=ext,
                         external_changed={"serde"})
        self.assertFalse(result["full"])
        self.assertEqual(result["crates"],
                         ["kumo-store", "kumo-server", "kumod"])
        self.assertFalse(result["drift"])
        self.assertFalse(result["wasm"])

    def test_lockfile_change_without_direct_consumer_falls_back_full(self):
        # A pure-transitive package change (no manifest edge) cannot
        # be proven narrow, so it must run everything.
        ext = {name: set() for name in CRATE_DIRS}
        ext["kumo-hooks"] = {"tokio"}
        result = compute(["Cargo.lock"], ext_dep_map=ext,
                         external_changed={"serde_core"})
        self.assertTrue(result["full"])
        self.assertEqual(result["crates"], ORDER)

    def test_root_and_lock_change_with_proven_consumer_stays_narrow(self):
        ext = {name: set() for name in CRATE_DIRS}
        ext["kumo-hooks"] = {"toml"}
        result = compute(["Cargo.toml", "Cargo.lock"], ext_dep_map=ext,
                         external_changed={"toml"})
        self.assertFalse(result["full"])
        self.assertEqual(result["crates"], ["kumo-hooks"])

    def test_force_full_all_zero_base(self):
        result = compute([], force_full=True)
        self.assertTrue(result["full"])
        self.assertEqual(result["crates"], ORDER)

    def test_empty_change_list(self):
        result = compute([])
        self.assertEqual(result["crates"], [])
        self.assertFalse(result["full"])
        self.assertFalse(result["drift"])
        self.assertFalse(result["wasm"])


class GraphParsingTests(unittest.TestCase):
    """load_graph against synthetic manifests on disk (temp dir)."""

    def _write(self, root, rel, text):
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def test_workspace_and_path_dependencies(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self._write(root, "Cargo.toml", """
[workspace]
resolver = "2"
members = [
    "crates/kumo-proto",
    "crates/kumo-client",
    "apps/kumo-rune",
]

[workspace.dependencies]
kumo-proto = { path = "crates/kumo-proto" }
serde = { version = "1.0" }
""")
            self._write(root, "crates/kumo-proto/Cargo.toml", """
[package]
name = "kumo-proto"
version = "0.1.0"

[dependencies]
serde = { workspace = true }
""")
            self._write(root, "crates/kumo-client/Cargo.toml", """
[package]
name = "kumo-client"
version = "0.1.0"

[dependencies]
kumo-proto = { workspace = true }

[target.'cfg(target_arch = "wasm32")'.dependencies]
kumo-proto = { workspace = true }
""")
            self._write(root, "apps/kumo-rune/Cargo.toml", """
[package]
name = "kumo-rune"
version = "0.1.0"

[dependencies]
kumo-proto = { workspace = true }
kumo-client = { path = "../../crates/kumo-client" }
tokio = { version = "1" }
""")
            graph = affected.load_graph(root)
            self.assertEqual(graph["crate_dirs"], {
                "kumo-proto": "crates/kumo-proto",
                "kumo-client": "crates/kumo-client",
                "kumo-rune": "apps/kumo-rune",
            })
            self.assertEqual(graph["dep_map"], {
                "kumo-proto": set(),
                "kumo-client": {"kumo-proto"},
                "kumo-rune": {"kumo-proto", "kumo-client"},
            })
            self.assertEqual(graph["order"],
                             ["kumo-proto", "kumo-client", "kumo-rune"])
            # External edges: workspace-inherited serde on proto, a
            # direct versioned tokio on rune, none on client.
            self.assertEqual(graph["ext_dep_map"], {
                "kumo-proto": {"serde"},
                "kumo-client": set(),
                "kumo-rune": {"tokio"},
            })

    def test_fallback_toml_parser(self):
        parsed = affected._parse_toml_fallback("""
[workspace]
members = [
    "crates/kumo-proto",
    "apps/kumo-rune",
]

[workspace.dependencies]
kumo-proto = { path = "crates/kumo-proto" }
serde = { version = "1.0" }

[package]
name = "kumo-rune"

[dependencies]
kumo-proto = { workspace = true }
kumo-client = { path = "../../crates/kumo-client" }
""")
        self.assertEqual(parsed["workspace"]["members"],
                         ["crates/kumo-proto", "apps/kumo-rune"])
        self.assertEqual(parsed["workspace"]["dependencies"]["kumo-proto"],
                         {"path": "crates/kumo-proto"})
        self.assertEqual(parsed["package"]["name"], "kumo-rune")
        self.assertEqual(parsed["dependencies"]["kumo-proto"],
                         {"workspace": True})
        self.assertEqual(parsed["dependencies"]["kumo-client"],
                         {"path": "../../crates/kumo-client"})


if __name__ == "__main__":
    unittest.main()
