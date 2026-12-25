"""Review GitHub diff metadata and added lines. Never execute or quote PR content."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
from urllib.parse import quote

MARKER = "<!-- riftclips-review-v1 -->"
RULES = [
    (r"\bunsafe\s*(?:\{|fn\b|impl\b)", "Check the safety invariants and document who guarantees them."),
    (r"\.(?:unwrap|expect)\s*\(", "Can input or an OS failure panic here? Check error handling."),
    (r"\b(?:todo|unimplemented|dbg)!\s*\(", "Check for unfinished work or debug output."),
    (r"\bCommand::new\s*\(", "Verify executable lookup and avoid passing external input to a shell."),
    (r"\bremove_dir_all\s*\(", "Check deletion boundaries, including junctions and symlinks."),
    (r"\b(?:danger_accept_invalid_certs|danger_accept_invalid_hostnames)\s*\(\s*true",
     "Certificate validation appears disabled. Restore verification."),
]


def added(patch):
    line = None
    for row in patch.splitlines():
        match = re.match(r"^@@ -[0-9,]+ \+([0-9]+)", row)
        if match:
            line = int(match[1])
        elif line is not None and row.startswith(("+", " ")):
            if row.startswith("+"):
                yield line, row[1:].strip()
            line += 1


def location(url, name, line=None):
    # Keep paths with Markdown, mentions or control characters out of the report.
    label = re.sub(r"[^A-Za-z0-9_./-]", "_", name)[:120]
    anchor = hashlib.sha256(name.encode()).hexdigest()
    suffix = f"R{line}" if line else ""
    return f"[{label}{f' L{line}' if line else ''}]({url}/files#diff-{anchor}{suffix})"


def report(pr, files, run=None):
    issues, positives, gaps = [], [], []
    rust = rust_tests = python_tests = docs = skipped = 0
    repo = os.environ["GITHUB_REPOSITORY"]
    url = f"https://github.com/{repo}/pull/{int(pr['number'])}"
    names = {f["filename"] for f in files}
    for file in files:
        name = file["filename"]
        patch = file.get("patch", "")
        if name.startswith(".github/workflows/"):
            issues.append(f"{location(url, name)} Check triggers, token permissions and trusted checkout refs.")
        if file["status"] == "removed":
            if name.startswith("tests/"):
                issues.append(f"{location(url, name)} Confirm removed tests have replacement coverage.")
            continue
        if name.endswith(".md") and file["additions"]:
            docs += 1
        if not name.endswith((".rs", ".yml", ".yaml", ".py")):
            continue
        rows = list(added(patch))
        if len(rows) != file["additions"]:
            skipped += 1
        if name.endswith(".rs"):
            rust += 1
            seen = set()
            for line, code in rows:
                if code.startswith("//"):
                    continue
                if re.match(r"#\[(?:tokio::)?test\]", code):
                    rust_tests += 1
                for pattern, advice in RULES:
                    if advice not in seen and re.search(pattern, code):
                        issues.append(f"{location(url, name, line)} {advice}")
                        seen.add(advice)
        elif name.startswith(".github/workflows/"):
            for line, code in rows:
                if re.match(r"(?:-\s+)?uses:\s*[^# ]+@", code) and not re.search(r"@[0-9a-f]{40}(?:\s|$)", code):
                    issues.append(f"{location(url, name, line)} Pin the action to a full commit SHA.")
        elif name.endswith(".py"):
            python_tests += sum(code.startswith("def test_") for _, code in rows)

    tests = rust_tests + python_tests
    if rust and not rust_tests:
        issues.append("Rust changed without visible new test declarations. Check existing regression coverage.")
    if tests:
        positives.append(f"Added lines include {tests} test declaration(s). Check their assertions.")
    if docs:
        positives.append(f"Documentation additions in {docs} Markdown file(s).")
    if {"Cargo.toml", "Cargo.lock"} <= names:
        positives.append("The manifest and lockfile changed together.")
    if skipped:
        gaps.append(f"{skipped} missing or partial patches. Inspect those files manually.")
    if len(files) != pr["changed_files"]:
        gaps.append("File list incomplete. Inspect the remaining files manually.")
    if run:
        link = f"[Windows CI](https://github.com/{repo}/actions/runs/{int(run['id'])})"
        if run["conclusion"] == "success":
            positives.insert(0, f"{link} passed for this revision.")
        else:
            issues.insert(0, f"{link} did not pass. Inspect the job logs before merging.")
    if len(issues) > 15:
        gaps.append(f"{len(issues) - 15} more review prompts omitted. Review the full diff.")
    sha = pr["head"]["sha"]
    if not re.fullmatch("[a-f0-9]{40}", sha):
        raise ValueError("Invalid revision")
    lines = [MARKER, f"## RiftClips review · {sha[:10]}",
             f"Inspected {len(files)} of {pr['changed_files']} files. Rule-based prompts require human judgement.",
             "", "### Things to check"]
    lines.extend(f"- {item}" for item in gaps + issues[:15] or ["No configured rule flagged a change."])
    lines.extend(["", "### Good signs"])
    lines.extend(f"- {item}" for item in positives or ["No positive signals detected yet."])
    lines.extend(["", "Checks selected added Rust lines, workflow changes and test/documentation signals. "
                  "Only the owner decides whether to merge."])
    return "\n".join(lines)


def api(path, method="GET", body=None):
    command = ["gh", "api", "--method", method, f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"]
    if body:
        command.extend(["--input", "-"])
    return json.loads(subprocess.check_output(command, input=json.dumps(body).encode() if body else None,
                                              timeout=30))


def publish(number, text, sha):
    # Use only a comment created by the Actions bot, never a contributor's comment.
    path = f"issues/{number}/comments"
    existing = None
    for page in range(1, 11):
        comments = api(f"{path}?per_page=100&page={page}")
        existing = next((c for c in comments if c["user"]["login"] == "github-actions[bot]"
                         and c["body"].startswith(MARKER)), None)
        if existing or len(comments) < 100:
            break
    else:
        raise ValueError("Too many comments to safely update the report")
    current = api(f"pulls/{number}")
    if current["state"] != "open" or current["head"]["sha"] != sha:
        return
    if existing:
        # An edit or rerun can arrive after Windows has already reported on this SHA.
        previous = existing["body"]
        if previous == text or ("[Windows CI]" in previous and "[Windows CI]" not in text
                                and previous.splitlines()[:2] == text.splitlines()[:2]):
            return
        api(f"issues/comments/{int(existing['id'])}", "PATCH", {"body": text})
    else:
        api(path, "POST", {"body": text})


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    run = event.get("workflow_run")
    if run:
        sha = run["head_sha"]
        # Fork runs may have an empty pull_requests array.
        owner = run["head_repository"]["owner"]["login"]
        head = quote(f"{owner}:{run['head_branch']}", safe="")
        candidates = api(f"pulls?state=open&head={head}&per_page=100")
        numbers = {item["number"] for item in run["pull_requests"]}
        matches = [p for p in candidates if p["head"]["sha"] == sha
                   and (not numbers or p["number"] in numbers)]
        if len(matches) != 1:
            return
        number = int(matches[0]["number"])
    else:
        number = int(event["number"])
        sha = event["pull_request"]["head"]["sha"]
    pr = api(f"pulls/{number}")
    if pr["state"] != "open" or pr["head"]["sha"] != sha:
        return
    files = []
    for page in range(1, 6):
        batch = api(f"pulls/{number}/files?per_page=30&page={page}")
        files.extend(batch)
        if len(batch) < 30:
            break
    text = report(pr, files, run)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as output:
        print(text, file=output)
    if run:
        publish(number, text, sha)


if __name__ == "__main__":
    main()
