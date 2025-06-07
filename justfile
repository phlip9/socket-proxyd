alias w := watch-ci

ci:
    cargo fmt
    cargo clippy -q --all-targets
    cargo test -q --lib --bin=socket-proxyd

watch-ci:
    cargo watch --shell "just ci"
