"""Check GitHub PR routes and identify the release for a protected master push."""
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib


def run(*args):
    return subprocess.check_output(args, text=True, encoding="utf-8").strip()


def version(ref):
    if not re.fullmatch(r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", ref):
        raise ValueError("Expected a branch named vMAJOR.MINOR.PATCH")
    return tuple(map(int, ref[1:].split(".")))


def route(pr, repo, package, previous):
    base, head = pr["base"]["ref"], pr["head"]["ref"]
    if base == "master":
        if (pr["head"]["repo"] or {}).get("full_name") != repo:
            raise ValueError("Only local version branches can release")
        if version(head) <= version(previous):
            raise ValueError("Release version must increase")
        target = head
    else:
        version(base)
        if head == "master" or re.fullmatch(r"v.*\..*\..*", head):
            raise ValueError("Open a topic PR against the version branch")
        target = base
    if target != package:
        raise ValueError("Cargo version must match the version branch")
    return target


def check_release_sync(pr):
    """Allow the v1.5.0 reconciliation to record ancestry only."""
    base, head = pr["base"], pr["head"]
    if not head.get("repo") or head["repo"]["full_name"] != base["repo"]["full_name"]:
        raise ValueError("Release sync must come from the same repository")

    # The version branch advances when this policy is merged. The sync must
    # start directly at its fork point, with no intervening topic commits.
    fork = run("git", "merge-base", base["sha"], head["sha"])
    master = run("git", "rev-parse", "--verify", "refs/remotes/origin/master")
    parents = run("git", "show", "-s", "--format=%P", head["sha"]).split()
    if parents != [fork, master]:
        raise ValueError("Expected a direct merge of current master into the version checkout")

    # Check both the submitted resolution and GitHub's tested PR merge.
    def tree(commit):
        return run("git", "rev-parse", "--verify", commit + "^{tree}")

    if tree(head["sha"]) != tree(fork) or tree("HEAD") != tree(base["sha"]):
        raise ValueError("Release sync must not change any files")


def check_topic_history(pr):
    # Version branches inherit release merges. Inspect only commits added by
    # the topic, excluding GitHub's synthetic pull request merge commit.
    if pr["base"]["ref"] == "master":
        return
    if (pr["base"]["ref"] == "v1.5.0"
            and pr["head"].get("ref") == "fix/reconcile-v1.5.0"):
        check_release_sync(pr)
        return
    commits = f'{pr["base"]["sha"]}..{pr["head"]["sha"]}'
    if run("git", "rev-list", "--merges", "--max-count=1", commits):
        raise ValueError("Keep topic history linear. Cherry-pick changes onto a fresh version checkout.")


def merged_pr(prs, sha, head):
    matches = [pr for pr in prs if pr["merged_at"] and pr["base"]["ref"] == "master"
               and pr["merge_commit_sha"] == sha and pr["head"]["sha"] == head]
    if len(matches) != 1:
        raise ValueError("Expected exactly one merged version PR for this commit")
    return matches[0]


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    repo = os.environ["GITHUB_REPOSITORY"]
    sha = os.environ["GITHUB_SHA"]
    if os.environ["GITHUB_EVENT_NAME"] == "pull_request":
        pr = event["pull_request"]
        base = pr["base"]["sha"]
        check_topic_history(pr)
    else:
        if event["ref"] != "refs/heads/master" or event["after"] != sha:
            raise ValueError("Expected a master push")
        base = event["before"]
        first, head = run("git", "show", "-s", "--format=%P", sha).split()
        if first != base:
            raise ValueError("Expected a merge onto the previous master")
        prs = json.loads(run("gh", "api", f"repos/{repo}/commits/{sha}/pulls"))
        pr = merged_pr(prs, sha, head)

    package = "v" + tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
    previous = "v" + tomllib.loads(run("git", "show", f"{base}:Cargo.toml"))["package"]["version"]
    tag = route(pr, repo, package, previous)
    if run("git", "tag", "--list", tag):
        raise ValueError("This version already has a tag")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"tag={tag}", file=output)


if __name__ == "__main__":
    main()
