# twine

A small banking system in Rust that demonstrates a real project layout:
a library crate with separated modules, typed error handling through
\`Result<(), String>\`, a thin binary that orchestrates a demo, and both
unit-style and integration tests. Only the standard library is used.

## Module layout

- \`src/lib.rs\`: library crate root; re-exports the public API
  (\`twine::Account\`, \`twine::BankAccount\`, \`twine::Bank\`).
- \`src/account.rs\`: the \`Account\` trait. \`deposit\` and \`withdraw\`
  return \`Result<(), String>\`; \`balance\` returns the current balance.
- \`src/bank_account.rs\`: the \`BankAccount\` struct and its \`Account\`
  implementation. Deposits must be positive; withdrawals must be positive
  and cannot exceed the balance, so it can never go negative.
- \`src/bank.rs\`: the \`Bank\` struct, which owns many accounts, looks them
  up by number, and propagates the \`Result\` values from the trait.
- \`src/error.rs\`: centralised error message constants and helpers, so the
  message text is never duplicated as magic strings.
- \`src/main.rs\`: binary entry point; a demonstration flow using the library.
- \`tests/banking_tests.rs\`: integration tests against the public API.

## Build and run

\`\`\`sh
cargo run
\`\`\`

## Run the tests

\`\`\`sh
cargo test
\`\`\`

## Example console output

\`\`\`text
=== twine: banking demo ===
Depositing 250.00 into ACC-1001...
Deposit succeeded.
Withdrawing 75.00 from ACC-2002...
Withdrawal succeeded.
Withdrawing 9999.00 from ACC-2002 (expected to fail)...
Withdrawal rejected: Insufficient funds
Account ACC-1001 (Ada Lovelace): balance = 750.00
Account ACC-2002 (Alan Turing): balance = 75.00
\`\`\`
