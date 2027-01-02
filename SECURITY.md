# Security

Report suspected vulnerabilities privately through the repository's Security tab when private reporting is enabled. Otherwise ask a maintainer for a private channel without posting exploit details. Include the version, Windows build, impact and minimal synthetic reproduction. Redact paths and account names. Exclude passwords, lockfiles, OBS settings, recordings and signing keys.

RiftClips runs with user permissions. Use trusted OBS and FFmpeg installations and a private, local library. Avoid shared writable directories, junctions, mapped drives and untrusted media. Review audio and video before sharing. Keep OBS authentication enabled.

LeagueRPC is an independently updated third-party process running with the same Windows user permissions. RiftClips verifies Haze’s Ed25519 signature over the binary SHA-256 digest, verifies the file and preserves Windows Internet-zone warnings. Upstream signs the digest, so version metadata also depends on GitHub HTTPS. Review key changes against Haze’s published key independently. Never accept replacement keys from release metadata. Report LeagueRPC engine issues through its upstream security channels. Treat LeagueRPC profile files, custom image URLs and logs as private.

RiftClips League requests use loopback HTTPS with a dedicated Riot CA, no proxy and no redirects. If League connectivity changes, verify the official certificate and client API before updating the bundled PEM. Never disable certificate checks. OBS uses authenticated local WebSocket. Do not expose its port to remote networks.

[Coach](COACHING.md) keeps pending League observations in memory and writes only confirmed games to the local Windows profile. Treat history and reference caches as private. Hashes are pseudonyms and file fingerprints, not encryption. Never attach these files, browser exports, model prompts or live client responses to public reports. Use synthetic fixtures. Coach and local AI are enabled by default. RiftClips verifies the pinned llama.cpp archive and model before inference. Keep the installation and local profile directories private. Disable AI in Settings → Coaching to stop automatic setup and inference. Treat public HTML and model output as untrusted.

Review changes to workflows, build scripts, dependencies, certificate material and process invocation carefully. Keep release credentials outside the checkout and away from pull request jobs.
