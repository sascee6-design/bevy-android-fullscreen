---
name: daylight-production-ci
description: Daylight workflow and Android build verification.
---
# Daylight

The sole workflow creates Android metadata in CI, uses cargo-apk2, the existing protected signing secrets, pinned upstream action commits and a release profile. A push to remaster-v1 also runs the workflow because GitHub requires a workflow_dispatch-only workflow to exist on the default branch before it can be dispatched. Do not claim runtime or BOLT optimization without verification. BOLT needs an appropriate matching profile and a compatible unstripped binary before packaging. Preserve signing secrets and avoid printing their values.
