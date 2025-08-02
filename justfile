alias w := watch-ci

ci *args:
    cargo fmt
    cargo clippy -q --all-targets
    cargo test -q --lib --bin=socket-proxyd {{ args }}

watch-ci:
    cargo watch --shell "just ci"

build-bench-iperf3:
    cargo build -p socket-proxyd --bin bench_iperf --release

# check if the kernel allows all perf events
[linux]
perf-check-not-paranoid:
    @./just/perf-check-not-paranoid.sh

[macos]
[no-exit-message]
perf-check-not-paranoid:
    @echo >&2 "error: perf and samply are not supported on macOS"
    @exit 1

# tell kernel to allow all perf events (requires sudo)
perf-reduce-paranoia:
    echo "-1" | sudo tee /proc/sys/kernel/perf_event_paranoid
    echo "0" | sudo tee /proc/sys/kernel/kptr_restrict

# `samply` profile `nix $cmd`
samply-bench-iperf3:
    just build-bench-iperf3
    @./just/samply.sh ./target/release/bench_iperf

# samply load profile in browser
samply-load file="profile.json.gz":
    samply load {{ file }}
