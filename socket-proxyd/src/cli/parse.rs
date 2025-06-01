use crate::cli::{Args, Destination};
use lexopt::prelude::*;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use crate::cli::time_span::parse_time_span;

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
                    let dest_str = val.string()?;
                    destination = Some(parse_destination(&dest_str)?);
                }
                _ => return Err(arg.unexpected()),
            }
        }

        Ok(Self {
            destination: destination
                .ok_or("missing destination argument (HOST:PORT or UNIX-DOMAIN-SOCKET-PATH)")?,
            connections_max,
            exit_idle_time,
        })
    }
}

fn print_help() {
    print!("{}", HELP);
}

pub(crate) fn parse_destination(value: &str) -> Result<Destination, lexopt::Error> {
    // Check for abstract Unix socket (starts with @)
    if let Some(abstract_name) = value.strip_prefix('@') {
        return Ok(Destination::UnixSocketAbstract(abstract_name.to_owned()));
    }

    // If it contains a colon, it must be a network address (SocketAddr or HostnamePort)
    if let Some(colon_pos) = value.rfind(':') {
        // Try parsing as a socket address first (IPv4:PORT or IPv6:PORT)
        if let Ok(socket_addr) = SocketAddr::from_str(value) {
            return Ok(Destination::SocketAddr(socket_addr));
        }

        // Try parsing as hostname:port
        let hostname = &value[..colon_pos];
        let port_str = &value[colon_pos + 1..];

        // Try to parse the port
        if let Ok(port) = u16::from_str(port_str) {
            return Ok(Destination::HostnamePort {
                hostname: hostname.to_string(),
                port,
            });
        }

        // Error if it contains a colon but we can't parse it as a network address
        return Err(lexopt::Error::ParsingFailed {
            value: "destination".to_owned(),
            error: "invalid network address format".into(),
        });
    }

    // No colon means it's a Unix socket path
    Ok(Destination::UnixSocketPath(PathBuf::from(value)))
}

fn parse_exit_idle_time(value: &str) -> Result<Duration, lexopt::Error> {
    let trimmed = value.trim();

    // Try parsing as a simple number (seconds)
    if let Ok(seconds) = trimmed.parse::<u64>() {
        return Ok(Duration::from_secs(seconds));
    }

    // Parse as time span with units
    parse_time_span(trimmed).map_err(|err| lexopt::Error::ParsingFailed {
        value: "--exit-idle-time".to_owned(),
        error: err.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_destination_socket_addr() {
        // IPv4 addresses
        assert_eq!(
            parse_destination("127.0.0.1:8080").unwrap(),
            Destination::SocketAddr("127.0.0.1:8080".parse().unwrap())
        );
        assert_eq!(
            parse_destination("10.0.0.1:443").unwrap(),
            Destination::SocketAddr("10.0.0.1:443".parse().unwrap())
        );

        // IPv6 addresses
        assert_eq!(
            parse_destination("[::1]:4040").unwrap(),
            Destination::SocketAddr("[::1]:4040".parse().unwrap())
        );
        assert_eq!(
            parse_destination("[2001:db8::1]:80").unwrap(),
            Destination::SocketAddr("[2001:db8::1]:80".parse().unwrap())
        );
    }

    #[test]
    fn test_parse_destination_hostname_port() {
        assert_eq!(
            parse_destination("example.com:443").unwrap(),
            Destination::HostnamePort {
                hostname: "example.com".to_string(),
                port: 443
            }
        );
        assert_eq!(
            parse_destination("localhost:8080").unwrap(),
            Destination::HostnamePort {
                hostname: "localhost".to_string(),
                port: 8080
            }
        );
        assert_eq!(
            parse_destination("my-service.local:3000").unwrap(),
            Destination::HostnamePort {
                hostname: "my-service.local".to_string(),
                port: 3000
            }
        );
    }

    #[test]
    fn test_parse_destination_unix_socket() {
        assert_eq!(
            parse_destination("/run/nginx/socket").unwrap(),
            Destination::UnixSocketPath(PathBuf::from("/run/nginx/socket"))
        );
        assert_eq!(
            parse_destination("/tmp/my.sock").unwrap(),
            Destination::UnixSocketPath(PathBuf::from("/tmp/my.sock"))
        );
        assert_eq!(
            parse_destination("./relative/path.socket").unwrap(),
            Destination::UnixSocketPath(PathBuf::from("./relative/path.socket"))
        );
    }

    #[test]
    fn test_parse_destination_abstract_unix_socket() {
        assert_eq!(
            parse_destination("@abstract_socket").unwrap(),
            Destination::UnixSocketAbstract("abstract_socket".into())
        );
        assert_eq!(
            parse_destination("@my_service").unwrap(),
            Destination::UnixSocketAbstract("my_service".into())
        );
        assert_eq!(
            parse_destination("@").unwrap(),
            Destination::UnixSocketAbstract("".into())
        );
    }

    #[test]
    fn test_parse_destination_invalid_network_addresses() {
        // String with colon but invalid port should be an error
        assert!(parse_destination("path:with:colons:invalid_port").is_err());

        // Port number too large should be an error
        assert!(parse_destination("example.com:99999").is_err());

        // Invalid IPv6 format should be an error
        assert!(parse_destination("[invalid:ipv6").is_err());

        // Hostname with invalid port should be an error
        assert!(parse_destination("hostname:not_a_port").is_err());
    }
}
