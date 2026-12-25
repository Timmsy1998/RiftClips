# Reviewing a pull request

Open **Checks → Code review → Summary** for an early report. Follow the file links in **Things to check** and check the assertions behind **Good signs**. A passing review job means the report ran. It cannot establish that a change is safe.

For same-repository PRs targeting `v1.1.0`, look for a single **RiftClips review** comment in the PR conversation. Opening, updating, editing, reopening or marking a PR ready refreshes the report. Check that the short revision matches the latest commit. Existing PRs need a new event after the workflow lands.

The Windows completion handler runs from the default branch and adds the CI result to the same comment. Fork and Dependabot PRs rely on this handler alone for comments. It needs `pull-requests: write` on the default branch. Closed PRs, superseded revisions and ambiguous fork matches are skipped.

Only the owner merges. Keep auto-merge disabled, the owner as the sole admin and the separate owner-only update rule active on master and version branches. The review never approves, requests changes or merges. Existing required checks remain in force.

## Scope and safety

- The report examines up to 150 changed files. It scans added Rust lines, flags workflow changes and checks for test declarations and documentation. It flags incomplete coverage. It cannot evaluate business logic or prove test quality.
- The preview job tests PR code read-only. The isolated comment job checks out the protected target commit for early reports and the default branch commit after Windows CI. It regenerates the report from the API. Never execute PR code or consume its artifacts in that job.
- Standard GitHub-hosted runners are free on this public repository. Both jobs skip private repositories. No API subscription, model, external review service or custom secret is required.
- To add a rule, update `RULES` in `.github/scripts/review.py` and add offline tests in `.github/scripts/test_review.py`. Run `python -B .github/scripts/test_review.py` from the repository root. Keep prompts actionable and avoid copying source into comments.
