<!-- factory:begin: factory init writes this section; edit outside it -->
## Factory

- Gate: `cargo fmt --all -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo clippy --locked --all-targets --features test-hooks -- -D warnings && cargo test --locked && cargo test --locked --features test-hooks`
- Verify: `cargo fmt --all -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo clippy --locked --all-targets --features test-hooks -- -D warnings && cargo test --locked && cargo test --locked --features test-hooks`
- Work is done when the gate passes. The verify is the full run: once, after review, before the push.
- Hooks: the factory's hooks watch every tool call. A command they refuse says why: do what it says, never work around it.
- Lab: this repo declares no stacks or devices, so it takes no devlab lease.
<!-- factory:end -->
