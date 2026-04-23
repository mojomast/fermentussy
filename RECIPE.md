# Rust Build Recipe

## Step 1: Scaffold
```bash
cp -r ~/builds/templates/rust/* ~/builds/<NAME>/
cd ~/builds/<NAME>
# Replace myproject in Cargo.toml, src/main.rs, tests/cli.rs
```

## Step 2: Core Module
- Implement library code in `src/lib.rs`
- Keep CLI thin in `src/main.rs`
- Add `clap = { version = "4", features = ["derive"] }` to Cargo.toml if CLI args are complex
- Use `anyhow` for error handling if needed (optional)

## Step 3: Tests
- Unit tests inline in `src/lib.rs` under `#[cfg(test)] mod tests { ... }`
- Integration tests in `tests/cli.rs` using `assert_cmd` and `predicates`
- `cargo test` runs everything
- Aim for 10+ unit tests and 3+ integration tests

## Step 4: Build & Verify
```bash
cargo build --release
cargo test
./target/release/<NAME> --help
```

## Step 5: README + .gitignore
- Write README.md with `cargo install --path .`, usage, test commands
- Ensure .gitignore ignores `/target`

## CRITICAL: Do NOT fall back to Python.
If the spec says Rust, you MUST produce a working Rust binary.
