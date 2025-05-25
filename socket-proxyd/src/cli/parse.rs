use crate::cli::Args;
use lexopt::prelude::*;

const HELP: &str = r#"
socket-proxyd - Bidirectionally proxy local sockets to another (possibly remote) socket

socket-proxyd [OPTIONS...] HOST:PORT
socket-proxyd [OPTIONS...] UNIX-DOMAIN-SOCKET-PATH

-h, --help
   Print a short help text and exit.

--version
   Print a short version string and exit.

--connections-max=, -c
   Sets the maximum number of simultaneous connections, defaults to
   256. If the limit of concurrent connections is reached further
   connections will be refused.

--exit-idle-time=
   Sets the time before exiting when there are no connections, defaults
   to never. Takes a unit-less value in seconds, or a time span
   value such as "5min 20s".
"#;

/// Ex: `socket-proxyd v1.2.3`
const PKG_ID: &str = concat!(env!("CARGO_PKG_NAME"), " v", env!("CARGO_PKG_VERSION"));

impl Args {
    pub(crate) fn try_from_env() -> Result<Self, lexopt::Error> {
        let mut destination = None;
        let mut connections_max = 256;
        let mut exit_idle_time = None;
        let mut parser = lexopt::Parser::from_env();

        while let Some(arg) = parser.next()? {
            match arg {
                Short('h') | Long("help") => {
                    print_help();
                    std::process::exit(0);
                }
                Short('V') | Long("version") => {
                    println!("{}", PKG_ID);
                    std::process::exit(0);
                }
                Short('c') | Long("connections-max") => {
                    connections_max = parser.value()?.parse()?;
                }
                Long("exit-idle-time") => {
                    let value = parser.value()?.string()?;
                    exit_idle_time = Some(parse_exit_idle_time(&value)?);
                }
                Value(val) if destination.is_none() => {
                    destination = Some(val.string()?);
                }
                _ => return Err(arg.unexpected()),
            }
        }

        Ok(Self {
            destination: destination.ok_or(
                "missing destination argument (HOST:PORT or
    UNIX-DOMAIN-SOCKET-PATH)",
            )?,
            connections_max,
            exit_idle_time,
        })
    }
}

fn parse_exit_idle_time(value: &str) -> Result<u64, lexopt::Error> {
    // TODO: implement full parsing logic
    value.parse().map_err(|_| lexopt::Error::ParsingFailed {
        value: "--exit-idle-time".to_owned(),
        error: format!("invalid time format").into(),
    })
}

fn print_help() {
    print!("{}", HELP);
}
