import unittest

from release import merged_pr, route, version


class ReleasePolicy(unittest.TestCase):
    def check(self, head, base="master", repo="owner/app", package="v1.0.0"):
        pr = {"head": {"ref": head, "repo": {"full_name": repo}}, "base": {"ref": base}}
        return route(pr, "owner/app", package, "v0.9.0")

    def test_allowed(self):
        self.assertEqual(self.check("feat/clips", "v1.0.0", "fork/app"), "v1.0.0")
        self.assertEqual(self.check("v1.0.0"), "v1.0.0")
        self.assertGreater(version("v1.10.0"), version("v1.9.0"))

    def test_rejected(self):
        for head, base in [("feat/clips", "master"), ("fix/a", "feat/b"),
                           ("master", "v1.0.0"), ("v1.1.0", "v1.0.0"),
                           ("v1.0.0-rc1", "master"), ("v01.0.0", "master"),
                           ("v1.1.0", "master")]:
            with self.subTest(head=head, base=base), self.assertRaises(ValueError):
                self.check(head, base)
        with self.assertRaises(ValueError):
            self.check("v1.0.0", repo="fork/app")
        with self.assertRaises(ValueError):
            self.check("v0.9.0", package="v0.9.0")

    def test_exact_merge(self):
        pr = {"merged_at": "now", "base": {"ref": "master"},
              "head": {"sha": "topic"}, "merge_commit_sha": "merged"}
        self.assertEqual(merged_pr([pr], "merged", "topic"), pr)
        for prs in ([], [pr, pr], [dict(pr, merged_at=None)], [dict(pr, head={"sha": "other"})]):
            with self.assertRaises(ValueError):
                merged_pr(prs, "merged", "topic")


if __name__ == "__main__":
    unittest.main()
