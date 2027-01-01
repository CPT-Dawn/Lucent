# Security policy

## Supported versions

Only the latest release gets security fixes. Older versions are not patched.

## Reporting a vulnerability

Please don't open a public issue for a security problem.

Report it privately through GitHub: [open a security advisory](https://github.com/CPT-Dawn/Lucent/security/advisories/new). Include what you found, how to reproduce it and the version or commit you tested.

You can expect a first reply within 7 days. Once a fix is out, you're welcome to be credited in the advisory.

## Checking a release

A maintainer's release has a signed tag (`git verify-tag`). A security fix to a dependency can be released automatically: its notes and its tag say so, the tag isn't signed, and it changes nothing in the packages but the fixed crates. Both kinds come from the same workflow, and its attestation tells them apart by the ref it ran on:

```sh
gh attestation verify FILE --repo CPT-Dawn/Lucent \
  --signer-workflow CPT-Dawn/Lucent/.github/workflows/release-bin.yml \
  --source-ref refs/tags/vX.Y.Z        # signed release; refs/heads/main for an automatic one
```
