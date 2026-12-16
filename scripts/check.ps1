# Format, lint and test the whole workspace (AGENTS.md rule 2). Stops at the first failure.
# "Continue": cargo writes progress to stderr, which Windows PowerShell 5.1 would otherwise treat as an error.
# Failures are detected through the exit codes below.
$ErrorActionPreference = "Continue"
Set-Location (Join-Path $PSScriptRoot "..")
cargo fmt --all
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo clippy --workspace --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo test --workspace
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build -p azo-core -p silverazo-core --no-default-features --target wasm32-unknown-unknown
exit $LASTEXITCODE
