alias w := watch-ci

ci:
    cargo fmt
    cargo clippy -q --all-targets
    cargo test -q --lib

watch-ci:
    cargo watch --why --shell "just ci"
