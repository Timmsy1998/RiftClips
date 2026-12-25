# Security

Report suspected vulnerabilities privately through the repository's Security tab when private reporting is enabled. Otherwise ask a maintainer for a private channel without posting exploit details. Include the version, Windows build, impact and minimal synthetic reproduction. Redact paths and account names. Exclude passwords, lockfiles, OBS settings, recordings and signing keys.

RiftClips runs with user permissions. Use trusted OBS and FFmpeg installations and a private, local library. Avoid shared writable directories, junctions, mapped drives and untrusted media. Review audio and video before sharing. Keep OBS authentication enabled.

League requests use loopback HTTPS with a dedicated Riot CA, no proxy and no redirects. If League connectivity changes, verify the official certificate and client API before updating the bundled PEM. Never disable certificate checks. OBS uses authenticated local WebSocket. Do not expose its port to remote networks.

Review changes to workflows, build scripts, dependencies, certificate material and process invocation carefully. Keep release credentials outside the checkout and away from pull request jobs.
