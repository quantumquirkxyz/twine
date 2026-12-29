# Security Policy

## Supported development line

Security fixes are prioritized for the current default branch and the latest open release line. This repository is under active development; do not assume that an unreleased branch or deployment is production-hardened.

## Reporting a vulnerability

Do not disclose exploitable vulnerabilities in public issues or pull requests.

Use GitHub's **Report a vulnerability** action in the repository's Security tab when private vulnerability reporting is enabled. If that option is unavailable, contact the repository owner through the private contact mechanism listed on the GitHub profile and request a confidential channel. Do not include secrets, wallet private keys, seed phrases, or production customer data in a report.

Please include:
- affected commit, branch, package, or deployment;
- impact and realistic attack prerequisites;
- minimal reproduction steps or a proof of concept that does not access third-party data;
- relevant logs and configuration with credentials removed;
- suggested mitigation, if known.

## Scope and security assumptions

- Solana/Anchor accounts are authoritative for current state and authorization.
- PostgreSQL is a rebuildable read projection and must not authorize on-chain writes.
- Twine does not request, store, or custody wallet private keys.
- Localnet program IDs and example secrets are not production credentials.
- A successful CI run is not a security audit or production-readiness certification.

Please allow time for investigation and a coordinated fix before public disclosure.
