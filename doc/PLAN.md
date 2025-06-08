Translation plan for `systemd-socket-proxyd` to Rust:

Core Architecture

Single-threaded event loop design using epoll on Linux / kqueue on macOS with:

1 Socket activation handler - Use `listen-fds` crate to get sockets from systemd/launchd
2 Connection manager - Tracks active proxy connections
3 Zero-copy proxy engine - Platform-specific implementations for data forwarding
4 Idle timeout manager - Simple timer integration with the event loop

Platform-Specific Proxy Implementation

Linux (zero-copy with splice):

 • Use splice() syscall with pipe buffers for zero-copy forwarding
 • Direct fd-to-fd transfers without userspace copying

macOS (generic fallback):

 • Traditional read/write with userspace buffers
 • Optimized buffer sizes and reuse


Dependencies Strategy

Minimal, high-leverage crates:

 • listen-fds (already available) - Socket activation
 • libc - Direct syscall access
 • socket2 - Cross-platform socket operations
 • mio - Event loop
 • log - Logging frontend


Implementation Phases

 1 CLI parsing and socket activation - Get sockets from systemd/launchd
 2 Basic event loop - Accept connections and establish server connections
 3 Generic proxy implementation - Read/write based forwarding
 4 Linux splice optimization - Zero-copy implementation
 5 Connection limits and idle timeout - Resource management
 6 Error handling and logging - Robust operation


Preserved Functionality

 • Socket activation support (systemd + launchd)
 • Connection limits (--connections-max)
 • Idle timeout (--exit-idle-time)
 • Both TCP and Unix domain socket destinations
 • Bidirectional proxying
 • Graceful connection handling

This design maintains the original's simplicity while leveraging Rust's safety and performance
characteristics, with platform-specific optimizations where they matter most.
