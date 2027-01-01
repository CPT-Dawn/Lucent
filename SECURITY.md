# Security policy

## Supported versions

Only the latest release gets security fixes. Older versions are not patched.

## Reporting a vulnerability

Please don't open a public issue for a security problem.

Report it privately through GitHub: [open a security advisory](https://github.com/CPT-Dawn/Lucent/security/advisories/new). Include what you found, how to reproduce it and the version or commit you tested.

You can expect a first reply within 7 days. Once a fix is out, you're welcome to be credited in the advisory.

## Checking a release

GitHub Actions makes the releases, and no maintainer signs them. What proves that a tarball is ours is GitHub's build attestation: it records the repository, the workflow and the branch that built the file. Check it with the [GitHub CLI](https://cli.github.com/):

```sh
gh attestation verify FILE --repo CPT-Dawn/Lucent \
  --signer-workflow CPT-Dawn/Lucent/.github/workflows/release-bin.yml \
  --source-ref refs/heads/main
```

The attestation covers the tarballs on the release page, which `lucent-bin` installs. The AUR package `lucent` builds from GitHub's source archive of the tag, and its PKGBUILD pins that archive's checksum.

Versions 2.0.0 to 2.2.1, and any release a maintainer makes by hand, have a signed tag (`git verify-tag vX.Y.Z`). To check the tarballs of 2.2.1 or of a release made by hand, use `--source-ref refs/tags/vX.Y.Z`. Older tarballs have no attestation. An automatic release's tag isn't signed, and its message and release notes say so.
