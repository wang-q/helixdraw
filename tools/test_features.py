"""Exercise dependency checks even when the transitive tree would look correct."""
import unittest

import check_features


class WorkspaceTests(unittest.TestCase):
    def setUp(self):
        self.packages = check_features.workspace()
        self.root = self.packages["helixdraw"]
        self.ir = next(dep for dep in self.root["dependencies"]
                       if dep["name"] == "helixdraw-ir")

    def test_real_workspace(self):
        check_features.check_workspace(self.packages)

    def test_transitive_ir_does_not_replace_the_direct_edge(self):
        self.root["dependencies"].remove(self.ir)
        with self.assertRaisesRegex(SystemExit, "helixdraw-ir"):
            check_features.check_workspace(self.packages)

    def test_registry_copy_cannot_replace_a_local_sibling(self):
        del self.ir["path"]
        with self.assertRaisesRegex(SystemExit, "helixdraw-ir"):
            check_features.check_workspace(self.packages)

    def test_sibling_requirement_must_match_the_exact_version(self):
        self.ir["req"] = "^" + self.root["version"]
        with self.assertRaisesRegex(SystemExit, "helixdraw-ir"):
            check_features.check_workspace(self.packages)

    def test_a_disabled_parser_feature_does_not_belong_in_the_writer(self):
        dependency = {"name": "helixtex", "kind": None, "optional": True}
        self.packages["helixdraw-render"]["dependencies"].append(dependency)
        with self.assertRaisesRegex(SystemExit, "helixtex"):
            check_features.check_workspace(self.packages)

    def test_a_component_cannot_drift_to_another_release(self):
        self.packages["helixdraw-typeset"]["version"] = "9.9.9"
        with self.assertRaisesRegex(SystemExit, "helixdraw-typeset"):
            check_features.check_workspace(self.packages)
