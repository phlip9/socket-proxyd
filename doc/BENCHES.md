# Benchmarks

## `client_num=1`

```
$ c run -p socket-proxyd --bin bench_iperf --release
   Compiling socket-proxyd v0.1.0 (/home/phlip9/dev/socket-proxyd/socket-proxyd)
    Finished `release` profile [optimized] target(s) in 0.35s
     Running `target/release/bench_iperf`
Running benchmarks with args: BenchArgs {
    proxy_connections_max: 256,
    proxy_exit_idle_time: None,
    client_test_time: 30s,
    client_zerocopy: true,
    client_num: 1,
}

Benchmark: baseline (no proxy)
Connecting to host ::1, port 5201
[  5] local ::1 port 58032 connected to ::1 port 5201
[ ID] Interval           Transfer     Bitrate         Retr  Cwnd
[  5]   0.00-1.00   sec  12.8 GBytes   110 Gbits/sec    0   1.31 MBytes
[  5]   1.00-2.00   sec  12.0 GBytes   103 Gbits/sec    0   1.31 MBytes
[  5]   2.00-3.00   sec  13.9 GBytes   120 Gbits/sec    0   1.31 MBytes
[  5]   3.00-4.00   sec  13.9 GBytes   120 Gbits/sec    0   1.31 MBytes
[  5]   4.00-5.00   sec  12.5 GBytes   107 Gbits/sec    0   1.31 MBytes
[  5]   5.00-6.00   sec  10.5 GBytes  90.0 Gbits/sec    0   1.31 MBytes
[  5]   6.00-7.00   sec  13.7 GBytes   117 Gbits/sec    0   1.31 MBytes
[  5]   7.00-8.01   sec  10.7 GBytes  91.8 Gbits/sec    0   1.37 MBytes
[  5]   8.01-9.00   sec  10.5 GBytes  90.1 Gbits/sec    0   1.44 MBytes
[  5]   9.00-10.00  sec  10.5 GBytes  89.8 Gbits/sec    0   1.44 MBytes
[  5]  10.00-11.01  sec  10.5 GBytes  90.1 Gbits/sec    0   1.44 MBytes
[  5]  11.01-12.00  sec  10.5 GBytes  90.5 Gbits/sec    0   1.44 MBytes
[  5]  12.00-13.00  sec  10.4 GBytes  89.6 Gbits/sec    0   1.44 MBytes
[  5]  13.00-14.00  sec  10.5 GBytes  89.9 Gbits/sec    0   1.44 MBytes
[  5]  14.00-15.00  sec  10.5 GBytes  90.5 Gbits/sec    0   2.19 MBytes
[  5]  15.00-16.00  sec  10.5 GBytes  90.5 Gbits/sec    0   2.19 MBytes
[  5]  16.00-17.00  sec  10.6 GBytes  90.8 Gbits/sec    0   2.19 MBytes
[  5]  17.00-18.01  sec  10.5 GBytes  90.4 Gbits/sec    0   2.19 MBytes
[  5]  18.01-19.00  sec  10.6 GBytes  90.7 Gbits/sec    0   2.19 MBytes
[  5]  19.00-20.00  sec  10.5 GBytes  90.1 Gbits/sec    0   2.19 MBytes
[  5]  20.00-21.00  sec  10.5 GBytes  90.6 Gbits/sec    0   2.19 MBytes
[  5]  21.00-22.01  sec  10.5 GBytes  90.5 Gbits/sec    0   2.19 MBytes
[  5]  22.01-23.01  sec  10.6 GBytes  90.7 Gbits/sec    0   2.19 MBytes
[  5]  23.01-24.00  sec  10.6 GBytes  91.3 Gbits/sec    0   2.19 MBytes
[  5]  24.00-25.01  sec  10.7 GBytes  91.5 Gbits/sec    0   2.19 MBytes
[  5]  25.01-26.00  sec  10.6 GBytes  91.3 Gbits/sec    0   2.19 MBytes
[  5]  26.00-27.00  sec  10.5 GBytes  90.1 Gbits/sec    0   2.19 MBytes
[  5]  27.00-28.00  sec  10.6 GBytes  91.0 Gbits/sec    3   2.19 MBytes
[  5]  28.00-29.00  sec  10.6 GBytes  90.7 Gbits/sec    0   2.19 MBytes
[  5]  29.00-30.00  sec  10.6 GBytes  91.5 Gbits/sec    0   2.19 MBytes
- - - - - - - - - - - - - - - - - - - - - - - - -
[ ID] Interval           Transfer     Bitrate         Retr
[  5]   0.00-30.00  sec   332 GBytes  95.0 Gbits/sec    3            sender
[  5]   0.00-30.00  sec   332 GBytes  95.0 Gbits/sec                  receiver

iperf Done.

Benchmark: proxy (generic)
Connecting to host ::1, port 34047
[  5] local ::1 port 34378 connected to ::1 port 34047
[ ID] Interval           Transfer     Bitrate         Retr  Cwnd
[  5]   0.00-1.00   sec  4.96 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]   1.00-2.00   sec  4.92 GBytes  42.3 Gbits/sec    0   1.50 MBytes
[  5]   2.00-3.00   sec  4.94 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]   3.00-4.00   sec  4.94 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]   4.00-5.01   sec  4.94 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]   5.01-6.01   sec  4.93 GBytes  42.3 Gbits/sec    0   1.50 MBytes
[  5]   6.01-7.00   sec  4.94 GBytes  42.5 Gbits/sec    0   1.50 MBytes
[  5]   7.00-8.00   sec  4.95 GBytes  42.5 Gbits/sec    0   1.50 MBytes
[  5]   8.00-9.00   sec  4.94 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]   9.00-10.00  sec  4.94 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]  10.00-11.01  sec  4.95 GBytes  42.5 Gbits/sec    0   1.50 MBytes
[  5]  11.01-12.00  sec  5.01 GBytes  43.0 Gbits/sec    0   1.50 MBytes
[  5]  12.00-13.00  sec  5.08 GBytes  43.7 Gbits/sec    0   1.50 MBytes
[  5]  13.00-14.01  sec  5.13 GBytes  44.0 Gbits/sec    0   1.50 MBytes
[  5]  14.01-15.00  sec  5.11 GBytes  43.9 Gbits/sec    0   1.50 MBytes
[  5]  15.00-16.00  sec  4.93 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]  16.00-17.00  sec  4.93 GBytes  42.4 Gbits/sec    0   1.50 MBytes
[  5]  17.00-18.00  sec  4.99 GBytes  42.8 Gbits/sec    0   1.50 MBytes
[  5]  18.00-19.00  sec  5.00 GBytes  43.0 Gbits/sec    0   1.50 MBytes
[  5]  19.00-20.00  sec  5.00 GBytes  43.0 Gbits/sec    0   1.50 MBytes
[  5]  20.00-21.00  sec  5.02 GBytes  43.2 Gbits/sec    0   1.50 MBytes
[  5]  21.00-22.00  sec  5.05 GBytes  43.3 Gbits/sec    0   1.50 MBytes
[  5]  22.00-23.00  sec  5.05 GBytes  43.4 Gbits/sec    0   1.50 MBytes
[  5]  23.00-24.00  sec  5.06 GBytes  43.4 Gbits/sec    0   1.50 MBytes
[  5]  24.00-25.00  sec  5.06 GBytes  43.4 Gbits/sec    0   1.50 MBytes
[  5]  25.00-26.00  sec  5.07 GBytes  43.5 Gbits/sec    0   1.50 MBytes
[  5]  26.00-27.00  sec  5.04 GBytes  43.3 Gbits/sec    0   1.50 MBytes
[  5]  27.00-28.00  sec  5.05 GBytes  43.4 Gbits/sec    0   1.50 MBytes
[  5]  28.00-29.00  sec  5.03 GBytes  43.3 Gbits/sec    0   1.50 MBytes
[  5]  29.00-30.01  sec  5.03 GBytes  43.2 Gbits/sec    0   1.50 MBytes
- - - - - - - - - - - - - - - - - - - - - - - - -
[ ID] Interval           Transfer     Bitrate         Retr
[  5]   0.00-30.01  sec   150 GBytes  42.9 Gbits/sec    0            sender
[  5]   0.00-30.05  sec   150 GBytes  42.9 Gbits/sec                  receiver

iperf Done.

Benchmark: proxy (splice)
Connecting to host ::1, port 45963
[  5] local ::1 port 36588 connected to ::1 port 45963
[ ID] Interval           Transfer     Bitrate         Retr  Cwnd
[  5]   0.00-1.01   sec  10.8 GBytes  92.6 Gbits/sec    0   3.37 MBytes
[  5]   1.01-2.00   sec  11.2 GBytes  96.6 Gbits/sec    0   3.37 MBytes
[  5]   2.00-3.00   sec  11.2 GBytes  96.4 Gbits/sec    0   3.37 MBytes
[  5]   3.00-4.00   sec  11.2 GBytes  96.2 Gbits/sec    0   3.37 MBytes
[  5]   4.00-5.00   sec  11.3 GBytes  97.0 Gbits/sec    0   3.37 MBytes
[  5]   5.00-6.00   sec  11.3 GBytes  96.9 Gbits/sec    0   3.37 MBytes
[  5]   6.00-7.00   sec  11.2 GBytes  96.4 Gbits/sec    0   3.37 MBytes
[  5]   7.00-8.00   sec  11.2 GBytes  96.2 Gbits/sec    0   3.37 MBytes
[  5]   8.00-9.01   sec  11.3 GBytes  96.9 Gbits/sec    0   3.37 MBytes
[  5]   9.01-10.01  sec  11.3 GBytes  97.0 Gbits/sec    0   3.37 MBytes
[  5]  10.01-11.01  sec  11.3 GBytes  96.9 Gbits/sec    0   3.37 MBytes
[  5]  11.01-12.00  sec  11.3 GBytes  96.9 Gbits/sec    0   3.37 MBytes
[  5]  12.00-13.01  sec  11.3 GBytes  96.7 Gbits/sec    0   3.37 MBytes
[  5]  13.01-14.01  sec  11.3 GBytes  96.7 Gbits/sec    0   3.37 MBytes
[  5]  14.01-15.00  sec  11.2 GBytes  96.6 Gbits/sec    0   3.37 MBytes
[  5]  15.00-16.00  sec  11.2 GBytes  96.0 Gbits/sec    0   3.37 MBytes
[  5]  16.00-17.00  sec  11.1 GBytes  95.7 Gbits/sec    0   3.37 MBytes
[  5]  17.00-18.00  sec  10.7 GBytes  91.9 Gbits/sec    0   3.37 MBytes
[  5]  18.00-19.00  sec  11.3 GBytes  97.2 Gbits/sec    0   3.37 MBytes
[  5]  19.00-20.00  sec  10.7 GBytes  92.1 Gbits/sec    0   3.37 MBytes
[  5]  20.00-21.00  sec  10.7 GBytes  92.1 Gbits/sec    0   3.37 MBytes
[  5]  21.00-22.00  sec  10.7 GBytes  92.0 Gbits/sec    0   3.37 MBytes
[  5]  22.00-23.00  sec  8.08 GBytes  69.4 Gbits/sec    1   3.37 MBytes
[  5]  23.00-24.00  sec  11.2 GBytes  96.2 Gbits/sec    0   3.37 MBytes
[  5]  24.00-25.00  sec  11.1 GBytes  95.3 Gbits/sec    0   3.37 MBytes
[  5]  25.00-26.01  sec  11.2 GBytes  96.2 Gbits/sec    0   3.37 MBytes
[  5]  26.01-27.00  sec  11.2 GBytes  95.9 Gbits/sec    0   3.37 MBytes
[  5]  27.00-28.00  sec  7.94 GBytes  68.2 Gbits/sec    4   3.37 MBytes
[  5]  28.00-29.00  sec  10.9 GBytes  93.6 Gbits/sec    0   3.50 MBytes
[ERROR] Connection error: Connection reset by peer (os error 104)
[  5]  29.00-30.00  sec  10.8 GBytes  92.6 Gbits/sec    0   3.50 MBytes
- - - - - - - - - - - - - - - - - - - - - - - - -
[ ID] Interval           Transfer     Bitrate         Retr
[  5]   0.00-30.00  sec   327 GBytes  93.7 Gbits/sec    5            sender
[  5]   0.00-30.05  sec   327 GBytes  93.6 Gbits/sec                  receiver

iperf Done.
```


```
$ RUSTFLAGS="-C target-cpu=x86-64-v3" c run -p socket-proxyd --bin bench_iperf --release
   Compiling socket-proxyd v0.1.0 (/home/phlip9/dev/socket-proxyd/socket-proxyd)
    Finished `release` profile [optimized] target(s) in 0.63s
     Running `target/release/bench_iperf`
Running benchmarks with args: BenchArgs {
    proxy_connections_max: 256,
    proxy_exit_idle_time: None,
    client_test_time: 30s,
    client_zerocopy: true,
    client_num: 1,
}

### Benchmark: iperf3 client -> iperf3 server (no proxy)
Connecting to host ::1, port 5201
[  5] local ::1 port 46840 connected to ::1 port 5201
[ ID] Interval           Transfer     Bitrate         Retr  Cwnd
[  5]   0.00-1.00   sec  10.9 GBytes  93.0 Gbits/sec    0   1.81 MBytes
[  5]   1.00-2.00   sec  12.0 GBytes   103 Gbits/sec    0   1.81 MBytes
[  5]   2.00-3.00   sec  14.1 GBytes   121 Gbits/sec    0   1.81 MBytes
[  5]   3.00-4.00   sec  14.1 GBytes   121 Gbits/sec    0   1.87 MBytes
[  5]   4.00-5.00   sec  14.2 GBytes   122 Gbits/sec    0   2.00 MBytes
[  5]   5.00-6.00   sec  12.5 GBytes   107 Gbits/sec    0   2.12 MBytes
[  5]   6.00-7.00   sec  10.5 GBytes  90.2 Gbits/sec    0   2.12 MBytes
[  5]   7.00-8.00   sec  10.6 GBytes  90.9 Gbits/sec    1   2.12 MBytes
[  5]   8.00-9.00   sec  10.7 GBytes  92.1 Gbits/sec    0   2.12 MBytes
[  5]   9.00-10.00  sec  10.7 GBytes  91.7 Gbits/sec    0   2.12 MBytes
[  5]  10.00-11.00  sec  10.6 GBytes  91.3 Gbits/sec    0   2.12 MBytes
[  5]  11.00-12.00  sec  10.7 GBytes  91.7 Gbits/sec    0   2.12 MBytes
[  5]  12.00-13.00  sec  10.7 GBytes  91.9 Gbits/sec    0   2.12 MBytes
[  5]  13.00-14.00  sec  10.7 GBytes  91.9 Gbits/sec    0   2.12 MBytes
[  5]  14.00-15.00  sec  10.7 GBytes  92.1 Gbits/sec    0   2.12 MBytes
[  5]  15.00-16.00  sec  10.7 GBytes  91.9 Gbits/sec    0   2.12 MBytes
[  5]  16.00-17.00  sec  10.8 GBytes  92.4 Gbits/sec    0   2.12 MBytes
[  5]  17.00-18.00  sec  10.7 GBytes  92.0 Gbits/sec    0   2.12 MBytes
[  5]  18.00-19.00  sec  10.7 GBytes  92.3 Gbits/sec    0   2.12 MBytes
[  5]  19.00-20.00  sec  10.7 GBytes  91.7 Gbits/sec    6   1.44 MBytes
[  5]  20.00-21.01  sec  10.6 GBytes  91.2 Gbits/sec    0   1.44 MBytes
[  5]  21.01-22.00  sec  10.6 GBytes  91.2 Gbits/sec    0   1.44 MBytes
[  5]  22.00-23.00  sec  12.0 GBytes   103 Gbits/sec    1   1.44 MBytes
[  5]  23.00-24.00  sec  14.2 GBytes   122 Gbits/sec    0   1.44 MBytes
[  5]  24.00-25.00  sec  14.0 GBytes   120 Gbits/sec    0   1.44 MBytes
[  5]  25.00-26.00  sec  14.5 GBytes   124 Gbits/sec    0   1.44 MBytes
[  5]  26.00-27.00  sec  14.5 GBytes   124 Gbits/sec    0   1.44 MBytes
[  5]  27.00-28.01  sec  14.4 GBytes   124 Gbits/sec    0   1.44 MBytes
[  5]  28.01-29.01  sec  14.2 GBytes   122 Gbits/sec    0   1.44 MBytes
[  5]  29.01-30.00  sec  13.4 GBytes   115 Gbits/sec    0   1.56 MBytes
- - - - - - - - - - - - - - - - - - - - - - - - -
[ ID] Interval           Transfer     Bitrate         Retr
[  5]   0.00-30.00  sec   360 GBytes   103 Gbits/sec    8            sender
[  5]   0.00-30.00  sec   360 GBytes   103 Gbits/sec                  receiver

iperf Done.

### Benchmark: iperf3 client -> socket-proxyd (generic) -> iperf3 server
Connecting to host ::1, port 46499
[  5] local ::1 port 56814 connected to ::1 port 46499
[ ID] Interval           Transfer     Bitrate         Retr  Cwnd
[  5]   0.00-1.00   sec  5.21 GBytes  44.6 Gbits/sec    0   3.81 MBytes
[  5]   1.00-2.00   sec  5.11 GBytes  43.9 Gbits/sec    0   3.81 MBytes
[  5]   2.00-3.00   sec  5.16 GBytes  44.3 Gbits/sec    0   3.81 MBytes
[  5]   3.00-4.00   sec  5.15 GBytes  44.3 Gbits/sec    0   3.81 MBytes
[  5]   4.00-5.00   sec  5.19 GBytes  44.6 Gbits/sec    0   3.81 MBytes
[  5]   5.00-6.00   sec  5.17 GBytes  44.4 Gbits/sec    0   3.81 MBytes
[  5]   6.00-7.00   sec  5.17 GBytes  44.4 Gbits/sec    0   3.81 MBytes
[  5]   7.00-8.00   sec  5.17 GBytes  44.4 Gbits/sec    0   3.81 MBytes
[  5]   8.00-9.00   sec  5.13 GBytes  44.0 Gbits/sec    0   3.81 MBytes
[  5]   9.00-10.00  sec  5.22 GBytes  44.8 Gbits/sec    0   3.81 MBytes
[  5]  10.00-11.00  sec  5.20 GBytes  44.7 Gbits/sec    0   3.81 MBytes
[  5]  11.00-12.00  sec  5.22 GBytes  44.8 Gbits/sec    0   3.81 MBytes
[  5]  12.00-13.00  sec  5.26 GBytes  45.2 Gbits/sec    0   3.81 MBytes
[  5]  13.00-14.00  sec  5.25 GBytes  45.1 Gbits/sec    0   3.81 MBytes
[  5]  14.00-15.00  sec  5.25 GBytes  45.1 Gbits/sec    0   3.81 MBytes
[  5]  15.00-16.00  sec  5.04 GBytes  43.3 Gbits/sec    0   3.81 MBytes
[  5]  16.00-17.00  sec  5.16 GBytes  44.3 Gbits/sec    0   3.81 MBytes
[  5]  17.00-18.00  sec  5.14 GBytes  44.2 Gbits/sec    0   3.81 MBytes
[  5]  18.00-19.00  sec  5.14 GBytes  44.2 Gbits/sec    0   3.81 MBytes
[  5]  19.00-20.00  sec  5.08 GBytes  43.6 Gbits/sec    0   3.81 MBytes
[  5]  20.00-21.00  sec  5.16 GBytes  44.3 Gbits/sec    0   3.81 MBytes
[  5]  21.00-22.00  sec  5.18 GBytes  44.5 Gbits/sec    0   3.81 MBytes
[  5]  22.00-23.01  sec  5.16 GBytes  44.4 Gbits/sec    0   3.81 MBytes
[  5]  23.01-24.00  sec  5.22 GBytes  44.9 Gbits/sec    0   3.81 MBytes
[  5]  24.00-25.00  sec  5.23 GBytes  44.9 Gbits/sec    0   3.81 MBytes
[  5]  25.00-26.00  sec  5.23 GBytes  45.0 Gbits/sec    0   3.81 MBytes
[  5]  26.00-27.00  sec  5.24 GBytes  45.0 Gbits/sec    0   3.81 MBytes
[  5]  27.00-28.00  sec  5.24 GBytes  45.1 Gbits/sec    0   3.81 MBytes
[  5]  28.00-29.00  sec  5.21 GBytes  44.8 Gbits/sec    0   3.81 MBytes
[  5]  29.00-30.01  sec  5.00 GBytes  42.9 Gbits/sec    0   3.81 MBytes
- - - - - - - - - - - - - - - - - - - - - - - - -
[ ID] Interval           Transfer     Bitrate         Retr
[  5]   0.00-30.01  sec   155 GBytes  44.5 Gbits/sec    0            sender
[  5]   0.00-30.05  sec   155 GBytes  44.4 Gbits/sec                  receiver

iperf Done.

### Benchmark: iperf3 client -> socket-proxyd (splice) -> iperf3 server
Connecting to host ::1, port 39143
[  5] local ::1 port 48946 connected to ::1 port 39143
[ ID] Interval           Transfer     Bitrate         Retr  Cwnd
[  5]   0.00-1.00   sec  11.3 GBytes  96.4 Gbits/sec    0   5.12 MBytes
[  5]   1.00-2.00   sec  10.8 GBytes  92.8 Gbits/sec    0   5.12 MBytes
[  5]   2.00-3.00   sec  11.1 GBytes  95.1 Gbits/sec    0   5.12 MBytes
[  5]   3.00-4.00   sec  11.4 GBytes  97.7 Gbits/sec    0   5.12 MBytes
[  5]   4.00-5.00   sec  11.4 GBytes  97.7 Gbits/sec    0   5.12 MBytes
[  5]   5.00-6.01   sec  11.2 GBytes  95.9 Gbits/sec    0   5.12 MBytes
[  5]   6.01-7.00   sec  10.8 GBytes  92.9 Gbits/sec    0   5.12 MBytes
[  5]   7.00-8.01   sec  11.3 GBytes  96.6 Gbits/sec    0   5.12 MBytes
[  5]   8.01-9.00   sec  11.4 GBytes  97.8 Gbits/sec    0   5.12 MBytes
[  5]   9.00-10.00  sec  11.4 GBytes  97.8 Gbits/sec    0   5.12 MBytes
[  5]  10.00-11.00  sec  11.1 GBytes  95.7 Gbits/sec    0   5.12 MBytes
[  5]  11.00-12.00  sec  10.7 GBytes  91.8 Gbits/sec    0   5.12 MBytes
[  5]  12.00-13.00  sec  10.8 GBytes  92.9 Gbits/sec    0   5.12 MBytes
[  5]  13.00-14.00  sec  11.1 GBytes  95.7 Gbits/sec    0   5.12 MBytes
[  5]  14.00-15.00  sec  11.1 GBytes  95.3 Gbits/sec    0   5.12 MBytes
[  5]  15.00-16.01  sec  11.2 GBytes  96.4 Gbits/sec    4   5.12 MBytes
[  5]  16.01-17.01  sec  11.3 GBytes  97.3 Gbits/sec    0   5.12 MBytes
[  5]  17.01-18.00  sec  11.3 GBytes  97.4 Gbits/sec    0   5.12 MBytes
[  5]  18.00-19.00  sec  8.30 GBytes  71.3 Gbits/sec    1   5.12 MBytes
[  5]  19.00-20.00  sec  11.0 GBytes  94.8 Gbits/sec    0   5.12 MBytes
[  5]  20.00-21.00  sec  11.3 GBytes  97.4 Gbits/sec    0   5.12 MBytes
[  5]  21.00-22.00  sec  11.3 GBytes  97.3 Gbits/sec    0   5.12 MBytes
[  5]  22.00-23.00  sec  11.3 GBytes  97.0 Gbits/sec    0   5.12 MBytes
[  5]  23.00-24.00  sec  11.3 GBytes  97.2 Gbits/sec    0   5.12 MBytes
[  5]  24.00-25.00  sec  11.3 GBytes  97.3 Gbits/sec    0   5.12 MBytes
[  5]  25.00-26.00  sec  11.3 GBytes  97.4 Gbits/sec    0   5.12 MBytes
[  5]  26.00-27.01  sec  11.3 GBytes  97.2 Gbits/sec    0   5.12 MBytes
[  5]  27.01-28.01  sec  11.3 GBytes  96.8 Gbits/sec    0   5.12 MBytes
[  5]  28.01-29.00  sec  10.7 GBytes  92.1 Gbits/sec    0   5.12 MBytes
[  5]  29.00-30.01  sec  10.7 GBytes  92.3 Gbits/sec    0   5.12 MBytes
- - - - - - - - - - - - - - - - - - - - - - - - -
[ ID] Interval           Transfer     Bitrate         Retr
[  5]   0.00-30.01  sec   332 GBytes  95.1 Gbits/sec    5            sender
[  5]   0.00-30.05  sec   332 GBytes  94.9 Gbits/sec                  receiver

iperf Done.
```
