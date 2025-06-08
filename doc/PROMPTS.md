# Prompt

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

# Prompt

Use `lexopt-v0.3` to implement the CLI described in `doc/MAN.md`.

- The `=` separating long options from their values is optional.
- For now, just stub out the parsing for `--exit-idle-time`.

Here is the `lexopt` example code:

```rust
struct Args {
    thing: String,
    number: u32,
    shout: bool,
}

fn parse_args() -> Result<Args, lexopt::Error> {
    use lexopt::prelude::*;

    let mut thing = None;
    let mut number = 1;
    let mut shout = false;
    let mut parser = lexopt::Parser::from_env();
    while let Some(arg) = parser.next()? {
        match arg {
            Short('n') | Long("number") => {
                number = parser.value()?.parse()?;
            }
            Long("shout") => {
                shout = true;
            }
            Value(val) if thing.is_none() => {
                thing = Some(val.string()?);
            }
            Long("help") => {
                println!("Usage: hello [-n|--number=NUM] [--shout] THING");
                std::process::exit(0);
            }
            _ => return Err(arg.unexpected()),
        }
    }

    Ok(Args {
        thing: thing.ok_or("missing argument THING")?,
        number,
        shout,
    })
}

fn main() -> Result<(), lexopt::Error> {
    let args = parse_args()?;
    let mut message = format!("Hello {}", args.thing);
    if args.shout {
        message = message.to_uppercase();
    }
    for _ in 0..args.number {
        println!("{}", message);
    }
    Ok(())
}
```

# Prompt

Implement the full `--exit-idle-time` CLI option parsing. Additionally, the
option should be a `Duration`. You will likely need to split parsing into
multiple functions. Prioritize clarity and correctness.

Handle the following cases:
- A single unit-less value in seconds (e.g., `600`).
- A time span value with units (e.g., `5min 20s`), supporting these units:
    + `s`/`sec`/`second`/`seconds` for seconds
    + `m`/`min`/`minute`/`minutes` for minutes
    + `h`/`hr`/`hour`/`hours` for hours
    + `d`/`day`/`days` for days


# Prompt

Parse the socket `destination` argument from the CLI. The destination type should
look something like:

```rust
pub enum Destination {
    // ex: /run/nginx/socket
    UnixSocketPath(PathBuf),
    // ex: 10.0.0.1:8080
    // ex: [::1]:4040
    SocketAddr(SocketAddr),
    // ex: example.com:443
    HostnamePort {
        hostname: String,
        port: u16,
    },
}
```

# Prompt

Translate the `systemd-socket-proxyd` utility from systemd to precisely
engineered, high-performance, low-level systems Rust code. Write the core
implementation in `socket-proxy/src/proxy.rs`.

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

Core Architecture:
- Single-threaded event loop design using `mio`
- Socket activation handler - Use `listen-fds` crate to get sockets from systemd/launchd
- Connection manager - Tracks active proxy connections with a HashMap
- Zero-copy proxying - Platform-specific implementations for data forwarding
- Idle timeout manager - Simple timer integration with the event loop

Dependencies: Minimal, high-leverage crates
- listen-fds (already available) - Socket activation
- libc - Direct syscall access
- socket2 - Cross-platform socket operations
- mio - Event loop
- log - Logging frontend

Platform-Specific Proxy Implementation:
- Linux (zero-copy with splice):
  • Use splice() syscall with pipe buffers for zero-copy forwarding
  • Direct fd-to-fd transfers without userspace copying
- macOS (generic fallback):
  • Traditional read/write with userspace buffers
  • Consider sendfile() where applicable
