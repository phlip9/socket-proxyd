# systemd-socket-proxyd

## SYNOPSIS

systemd-socket-proxyd - Bidirectionally proxy local sockets to another
(possibly remote) socket

```
systemd-socket-proxyd [OPTIONS...] HOST:PORT
systemd-socket-proxyd [OPTIONS...] UNIX-DOMAIN-SOCKET-PATH
```

## DESCRIPTION

systemd-socket-proxyd is a generic socket-activated network socket
forwarder proxy daemon for IPv4, IPv6 and UNIX stream sockets. It may be
used to bi-directionally forward traffic from a local listening socket
to a local or remote destination socket.

One use of this tool is to provide socket activation support for
services that do not natively support socket activation. On behalf of
the service to activate, the proxy inherits the socket from systemd,
accepts each client connection, opens a connection to a configured
server for each client, and then bidirectionally forwards data between
the two.

This utility's behavior is similar to socat(1). The main differences for
systemd-socket-proxyd are support for socket activation with "Accept=no"
and an event-driven design that scales better with the number of
connections.

## OPTIONS

The following options are understood:

```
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
   to infinity. Takes a unit-less value in seconds, or a time span
   value such as "5min 20s".
```

## EXIT STATUS

On success, 0 is returned, a non-zero failure code otherwise.

## EXAMPLE

Use two services with a dependency and no namespace isolation.

(1) proxy-to-nginx.socket

```
[Socket]
ListenStream=80

[Install]
WantedBy=sockets.target
```

(2) proxy-to-nginx.service

```
[Unit]
Requires=nginx.service
After=nginx.service
Requires=proxy-to-nginx.socket
After=proxy-to-nginx.socket

[Service]
ExecStart=/lib/systemd/systemd-socket-proxyd /run/nginx/socket
PrivateTmp=yes
PrivateNetwork=yes
```

(3) nginx.conf

```
   [...]
   server {
       listen       unix:/run/nginx/socket;
       [...]
```

(4) Enabling the proxy

```
# systemctl enable --now proxy-to-nginx.socket
$ curl http://localhost:80/
```

If nginx.service has StopWhenUnneeded= set, then passing
--exit-idle-time= to systemd-socket-proxyd allows both services to stop
during idle periods.
