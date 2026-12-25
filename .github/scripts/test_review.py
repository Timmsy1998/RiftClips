"""Offline tests for report content, revision checks and comment ownership."""
import os
import unittest
from unittest.mock import patch

import review

SHA = "a" * 40
PR = {"number": 7, "head": {"sha": SHA}, "state": "open", "changed_files": 1}


def change(name, *lines):
    return {"filename": name, "status": "modified", "additions": len(lines),
            "patch": "@@ -2 +5 @@\n" + "\n".join("+" + line for line in lines)}


@patch.dict(os.environ, GITHUB_REPOSITORY="owner/repo")
class ReviewTests(unittest.TestCase):
    def test_line_numbers(self):
        diff = "@@ -2,2 +3,2 @@\n-old\n context\n+first\n@@ -9 +12 @@\n+second"
        self.assertEqual(list(review.added(diff)), [(4, "first"), (12, "second")])

    def test_positive_and_negative(self):
        file = change("src/foo.rs", "unsafe {", "#[test]", "// foo.unwrap()")
        text = review.report(PR, [file], {"id": 42, "conclusion": "success"})
        for expected in ("src/foo.rs L5", "safety invariants", "1 test", "passed", "/pull/7/files#"):
            self.assertIn(expected, text)
        self.assertNotIn("panic", text)

    def test_partial_coverage_and_failure(self):
        file = change("src/foo.rs", "input.unwrap()")
        del file["patch"]
        text = review.report(dict(PR, changed_files=2), [file], {"id": 4, "conclusion": "failure"})
        for expected in ("without visible", "incomplete", "partial patches", "did not pass"):
            self.assertIn(expected, text)

    def test_untrusted_data(self):
        file = change("src/](bad)\n@owner.rs", 'todo!("private value")')
        text = review.report(PR, [file])
        for unexpected in ("](bad)", "@owner", "private value"):
            self.assertNotIn(unexpected, text)

    def test_action_pinning(self):
        file = change(".github/workflows/ci.yml", "- uses: a/b@v1", "- uses: a/b@" + SHA)
        self.assertEqual(review.report(PR, [file]).count("Pin the action"), 1)

    @patch("review.api")
    def test_stale_revision_never_posts(self, api):
        api.side_effect = [[], PR]
        review.publish(7, "report", "b" * 40)
        self.assertEqual(api.call_count, 2)

    @patch("review.api")
    def test_preview_preserves_completed_ci_for_same_revision(self, api):
        final = review.report(PR, [], {"id": 42, "conclusion": "success"})
        bot = {"user": {"login": "github-actions[bot]"}, "id": 11, "body": final}
        api.side_effect = [[bot], PR, [bot], PR]
        review.publish(7, review.report(PR, []), SHA)
        review.publish(7, final, SHA)
        self.assertEqual(api.call_count, 4)

    @patch("review.api")
    def test_preview_replaces_previous_revision(self, api):
        old = dict(PR, head={"sha": "b" * 40})
        final = review.report(old, [], {"id": 42, "conclusion": "success"})
        bot = {"user": {"login": "github-actions[bot]"}, "id": 11, "body": final}
        api.side_effect = [[bot], PR, {}]
        text = review.report(PR, [])
        review.publish(7, text, SHA)
        api.assert_called_with("issues/comments/11", "PATCH", {"body": text})

    @patch("review.api")
    def test_comment_ownership(self, api):
        fake = {"user": {"login": "contributor"}, "id": 10, "body": review.MARKER}
        bot = dict(fake, id=11, user={"login": "github-actions[bot]"})
        api.side_effect = [[fake], PR, {}, [fake, bot], PR, {}]
        review.publish(7, "first", SHA)
        api.assert_called_with("issues/7/comments", "POST", {"body": "first"})
        review.publish(7, "second", SHA)
        api.assert_called_with("issues/comments/11", "PATCH", {"body": "second"})


if __name__ == "__main__":
    unittest.main()
