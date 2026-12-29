# Solana / Anchor workspace

This directory is an independent Anchor 0.32.2 workspace using the Solana 2.3.0 toolchain. It is deliberately excluded from the root application Cargo workspace.

## Layout

- `Cargo.toml`: standalone Anchor Cargo workspace.
- `Anchor.toml`: Anchor CLI configuration.
- `programs/twine-program`: on-chain inventory program.
- `tests/twine.ts`: local-validator integration tests.
- `package.json`: TypeScript test tooling.

## Commands

From this directory:

```sh
yarn install
cargo test --workspace
anchor build
anchor test
```

The root CI runs Anchor host-side Rust unit tests and TypeScript type-checking. Running `anchor test` with a local validator is the end-to-end instruction validation step.


The validator integration workflow is available under `.github/workflows/anchor-integration.yml`; it installs the pinned Solana/Anchor toolchains, generates ephemeral local program keys, and runs `anchor test` on pushes that change the Anchor workspace.

Anchor Version Manager is installed from the maintained Coral Anchor repository; validator workflow runs are serialized per branch. The Solana CLI installation provides the matching `cargo-build-sbf` executable; the CI workflow verifies and uses that bundled tool rather than installing a second conflicting copy.


The Anchor program manifest pins selected transitive crates (including `unicode-segmentation`, `proc-macro-crate`, and `toml_parser`) to releases compatible with the Solana SBF platform-tools Cargo toolchain. Keep `programs/Cargo.lock` committed and regenerate it with the Anchor workspace toolchain when changing these constraints.
