# Reviewing a pull request

Open **Checks → Code review → Summary** for an early report. Follow the file links in **Things to check** and check the assertions behind **Good signs**. A passing review job means the report ran. It cannot establish that a change is safe.

Once `review.yml` is on the default branch, completing the Windows workflow on a public PR also creates or refreshes a single Actions comment with a link to CI. Check that the short revision matches the latest commit. While CI runs, an older comment may still be visible. Closed PRs, superseded revisions and ambiguous fork matches are skipped.

Only the owner merges. Keep auto-merge disabled, the owner as the sole admin and the separate owner-only update rule active on master and version branches. The review never approves, requests changes or merges. Existing required checks remain in force.

## Scope and safety

- The report examines up to 150 changed files. It scans added Rust lines, flags workflow changes and checks for test declarations and documentation. It flags incomplete coverage. It cannot evaluate business logic or prove test quality.
- The PR job is read-only. The comment job runs default-branch code after Windows CI, reads the GitHub API and only writes an issue comment. Never execute PR code or consume its artifacts in that job.
- Standard GitHub-hosted runners are free on this public repository. Both jobs skip private repositories. No API subscription, model, external review service or custom secret is required.
- To add a rule, update `RULES` in `.github/scripts/review.py` and add offline tests in `.github/scripts/test_review.py`. Run `python -B .github/scripts/test_review.py` from the repository root. Keep prompts actionable and avoid copying source into comments.
