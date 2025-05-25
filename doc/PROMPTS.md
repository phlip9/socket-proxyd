Plan a translation of the `systemd-socket-proxyd` utility from systemd C source
to precisely engineered, high-performance, low-level systems Rust code.

Target design tradeoffs:
- Hyper-focused design on socket-activated socket proxying
- Support Linux like the original with macOS as a new secondary target
- Preserve original functionality as much as possible
- Be minimal and efficient, avoiding unnecessary abstractions
- Single-threaded or thread-per-core
- Proxying between sockets should be zero-copy using `splice` on Linux, though
  macOS will need a generic fallback.
- Use only high-leverage dependencies.
- Reduce binary bloat by avoiding unnecessary features and dependencies.
