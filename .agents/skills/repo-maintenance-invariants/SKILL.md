---
name: repo-maintenance-invariants
description: Branch isolation and artifact verification.
---
# Branch safety

Keep main read-only. Push explicitly to remaster-v1. Keep one workflow in the branch and do not merge without explicit permission. Builds run in GitHub Actions, not locally. The APK and Cargo.lock are distributed with SHA256SUMS; validate checksums after download. Production screenshots and a real runtime smoke test are not yet implemented.
