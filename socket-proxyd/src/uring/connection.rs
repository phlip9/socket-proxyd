#![allow(dead_code)]

#[allow(unused_imports)]
use std::os::fd::RawFd;

// type IoSq<'a> = io_uring::SubmissionQueue<'a, Entry>;
//
// pub struct Connection {}
//
// struct State {
//     pipe_tx: RawFd,
//     pipe_rx: RawFd,
// }

// mod pipe {
//     use io_uring::squeue::PushError;
//
//     use super::*;
//     use std::io;
//     use std::os::fd::RawFd;
//
//     pub fn new(size: usize) -> io::Result<(RawFd, RawFd, usize)> {
//         let mut fds = [0; 2];
//         let res = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
//         if res == -1 {
//             return Err(io::Error::last_os_error());
//         }
//         let (rx, tx) = (fds[0], fds[1]);
//
//         // Set the pipe buffer size
//         let set_result = unsafe { libc::fcntl(rx, libc::F_SETPIPE_SZ, size as libc::c_int) };
//         if set_result == -1 {
//             return Err(io::Error::last_os_error());
//         }
//
//         // Get the actual pipe buffer size
//         let actual_size = unsafe { libc::fcntl(rx, libc::F_GETPIPE_SZ) };
//         if actual_size == -1 {
//             return Err(io::Error::last_os_error());
//         }
//
//         Ok((rx, tx, actual_size as usize))
//     }
// }

#[cfg(test)]
mod test {
    use io_uring::squeue::{self, Flags};
    use io_uring::types::{DestinationSlot, Fd, Fixed};
    use std::io;
    use std::io::{Read as _, Write as _};
    use std::mem;
    use std::net::SocketAddr;
    use std::net::TcpListener;
    use std::net::{Ipv6Addr, TcpStream};
    use std::os::fd::AsRawFd;
    use std::thread;

    use crate::uring::buf_ring::{IouBufRing, pagesize};
    use crate::uring::op::UserData;

    use super::*;

    use io_uring::{IoUring, Probe};
    use io_uring::{cqueue, opcode};
    use socket2::SockAddr;

    #[test]
    fn probe_features() {
        let ring = IoUring::new(1).unwrap();
        let mut probe = Probe::new();
        ring.submitter().register_probe(&mut probe).unwrap();
        assert!(probe.is_supported(opcode::Accept::CODE));
        assert!(probe.is_supported(opcode::AcceptMulti::CODE));
        assert!(probe.is_supported(opcode::Connect::CODE));
        assert!(probe.is_supported(opcode::Shutdown::CODE));
        assert!(probe.is_supported(opcode::Splice::CODE));
    }

    #[test]
    fn test_basic_connection() {
        let echo_server_listener =
            TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let echo_server_addr = echo_server_listener.local_addr().unwrap();
        let echo_server = thread::spawn(move || {
            let (mut stream, _) = echo_server_listener.accept().unwrap();
            let mut buf = [0; 1024];
            loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                stream.write_all(&buf[..n]).unwrap();
            }
        });

        let cid = 1;
        let mut ring = IoUring::new(8).unwrap();
        let (submitter, mut sq, mut cq) = ring.split();

        // `socket`
        let user_data = UserData::new(cid, opcode::Socket::CODE, 0);
        let sqe = opcode::Socket::new(
            socket2::Domain::IPV6.into(),
            socket2::Type::STREAM.cloexec().into(),
            socket2::Protocol::TCP.into(),
        )
        .build()
        .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };
        sq.sync();

        submitter.submit_and_wait(1).unwrap();
        cq.sync();
        let cqe = cq.next().unwrap();
        assert_eq!(UserData::from_u64(cqe.user_data()), user_data);
        let fd = cqe.raw_fd().unwrap();

        // `connect`
        let addr = SockAddr::from(echo_server_addr);
        let user_data = UserData::new(cid, opcode::Connect::CODE, fd);
        let sqe = opcode::Connect::new(Fd(fd), addr.as_ptr(), addr.len())
            .build()
            .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };
        sq.sync();

        submitter.submit_and_wait(1).unwrap();
        cq.sync();
        let cqe = cq.next().unwrap();
        assert_eq!(UserData::from_u64(cqe.user_data()), user_data);

        // `send`
        let user_data = UserData::new(cid, opcode::Send::CODE, fd);
        let send_buf = b"Hello, world!";
        let sqe =
            opcode::Send::new(Fd(fd), send_buf.as_ptr(), send_buf.len() as u32)
                .build()
                .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };
        sq.sync();

        submitter.submit_and_wait(1).unwrap();
        cq.sync();
        let cqe = cq.next().unwrap();
        assert_eq!(cqe.result(), send_buf.len() as i32);
        assert_eq!(UserData::from_u64(cqe.user_data()), user_data);

        // `recv`
        let user_data = UserData::new(cid, opcode::Recv::CODE, fd);
        let mut recv_buf = [0u8; 1024];
        let sqe = opcode::Recv::new(
            Fd(fd),
            recv_buf.as_mut_ptr(),
            recv_buf.len() as u32,
        )
        .build()
        .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };
        sq.sync();

        cq.sync();
        submitter.submit_and_wait(1).unwrap();
        cq.sync();
        let cqe = cq.next().unwrap();
        assert_eq!(cqe.result(), send_buf.len() as i32);
        assert_eq!(UserData::from_u64(cqe.user_data()), user_data);
        assert_eq!(&recv_buf[..cqe.result() as usize], send_buf);

        // `close`
        let user_data = UserData::new(cid, opcode::Close::CODE, fd);
        let sqe = opcode::Close::new(Fd(fd))
            .build()
            .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };
        sq.sync();

        submitter.submit_and_wait(1).unwrap();
        cq.sync();
        let cqe = cq.next().unwrap();
        assert_eq!(cqe.result(), 0);
        assert_eq!(UserData::from_u64(cqe.user_data()), user_data);

        echo_server.join().unwrap();
    }

    #[test]
    fn test_basic_batching() {
        let server_listener =
            TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let server_addr = server_listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = server_listener.accept().unwrap();
            let mut buf = Vec::new();
            stream.read_to_end(&mut buf).unwrap();

            assert_eq!(buf, b"Hello, world!");
        });

        let cid = 1;
        let mut ring: IoUring<squeue::Entry, cqueue::Entry> =
            IoUring::builder()
                .setup_defer_taskrun()
                .setup_single_issuer()
                .build(8)
                .unwrap();
        let (submitter, mut sq, mut cq) = ring.split();

        let nfds = 2;
        submitter.register_files_sparse(nfds).unwrap();

        // (1/5) `socket` (direct)
        let sock_fd = Fixed(0);
        let user_data =
            UserData::new(cid, opcode::Socket::CODE, sock_fd.0 as i32);
        let sqe = opcode::Socket::new(
            socket2::Domain::IPV6.into(),
            socket2::Type::STREAM.into(),
            socket2::Protocol::TCP.into(),
        )
        .file_index(Some(
            DestinationSlot::try_from_slot_target(sock_fd.0).unwrap(),
        ))
        .build()
        .flags(Flags::IO_LINK | Flags::SKIP_SUCCESS)
        .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };

        // (2/5) `connect`
        let addr = SockAddr::from(server_addr);
        let user_data =
            UserData::new(cid, opcode::Connect::CODE, sock_fd.0 as i32);
        let sqe = opcode::Connect::new(sock_fd, addr.as_ptr(), addr.len())
            .build()
            .flags(Flags::IO_LINK | Flags::SKIP_SUCCESS)
            .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };

        // (3/5) `send` "Hello"
        let user_data =
            UserData::new(cid, opcode::Send::CODE, sock_fd.0 as i32);
        let send_buf = b"Hello";
        let sqe = opcode::Send::new(
            sock_fd,
            send_buf.as_ptr(),
            send_buf.len() as u32,
        )
        .flags(libc::MSG_WAITALL)
        .build()
        .flags(Flags::IO_LINK | Flags::SKIP_SUCCESS)
        .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };

        // (4/5) `send` ", world!"
        let user_data =
            UserData::new(cid, opcode::Send::CODE, sock_fd.0 as i32);
        let send_buf = b", world!";
        // let sqe = opcode::Send::new(Fixed(123), send_buf.as_ptr(), send_buf.len() as u32)
        let sqe = opcode::Send::new(
            sock_fd,
            send_buf.as_ptr(),
            send_buf.len() as u32,
        )
        .flags(libc::MSG_WAITALL)
        .build()
        .flags(Flags::IO_HARDLINK | Flags::SKIP_SUCCESS)
        .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };

        // (5/5) `close`
        let user_data =
            UserData::new(cid, opcode::Close::CODE, sock_fd.0 as i32);
        let sqe = opcode::Close::new(sock_fd)
            .build()
            .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };

        // // (5/5) `shutdown`
        // let user_data = UserData::new(cid, opcode::Shutdown::CODE, sock_fd.0 as i32);
        // let sqe = opcode::Shutdown::new(sock_fd, libc::SHUT_WR)
        //     .build()
        //     .user_data(user_data.to_u64());
        // unsafe { sq.push(&sqe).unwrap() };

        // Submit all the requests and wait for completions
        sq.sync();

        submitter.submit_and_wait(1).unwrap();
        cq.sync();

        server.join().unwrap();

        for cqe in &mut cq {
            dbg!(&cqe);
            let _ = dbg!(cqe.result_ok());
            let _ = dbg!(cqe.flags());
            dbg!(UserData::from_u64(cqe.user_data()));
        }
    }

    // #[test]
    // fn basic_pipe() {
    //     let server_listener =
    //         TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0))).unwrap();
    //     let server_addr = server_listener.local_addr().unwrap();
    //     let is_done = Arc::new(AtomicBool::new(false));
    //     let is_done_clone = is_done.clone();
    //     let server = thread::spawn(move || {
    //         let (mut stream, _) = server_listener.accept().unwrap();
    //         let mut buf = Vec::new();
    //         stream.read_to_end(&mut buf).unwrap();
    //
    //         is_done.store(true, Ordering::Relaxed);
    //         assert_eq!(buf, b"Hello, world!");
    //     });
    // }
    //
    // #[test]
    // fn test_pipe() {
    //     let mut ring = IoUring::new(8).unwrap();
    //
    //     let (rx, tx, _size) = pipe::new(8 << 10).unwrap();
    //
    //     let mut ring: IoUring<squeue::Entry, cqueue::Entry> = IoUring::builder()
    //         .setup_defer_taskrun()
    //         .setup_single_issuer()
    //         .build(8)
    //         .unwrap();
    //     let (submitter, mut sq, mut cq) = ring.split();
    //
    //     // Register the pipe file descriptors
    //     submitter.register_files_sparse(2).unwrap();
    //
    //     let cid = 1;
    //     let user_data = UserData::new(cid, opcode::FilesUpdate::CODE, 0);
    //     let fds = [rx, tx];
    //     let sqe = opcode::FilesUpdate::new(fds.as_ptr(), fds.len() as u32)
    //         .offset(0)
    //         .build()
    //         .user_data(user_data.to_u64());
    //     unsafe { sq.push(&sqe).unwrap() };
    // }

    #[test]
    fn test_page_size() {
        let page_size = unsafe { ::libc::sysconf(::libc::_SC_PAGESIZE) };
        dbg!(page_size);
    }

    #[test]
    fn test_basic_zero_copy() {
        let server_listener =
            TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let server_addr = server_listener.local_addr().unwrap();

        let client = thread::spawn(move || {
            let mut stream = TcpStream::connect(server_addr).unwrap();

            stream.write_all(b"Hello, world!").unwrap();

            let mut buf = Vec::new();
            stream.read_to_end(&mut buf).unwrap();

            assert_eq!(buf, b"Hello, world!");
        });

        let cid = 1;
        let mut ring: IoUring<squeue::Entry, cqueue::Entry> =
            IoUring::builder()
                .setup_defer_taskrun()
                .setup_single_issuer()
                .build(8)
                .unwrap();
        let (mut submitter, mut sq, mut cq) = ring.split();

        let nfds = 2;
        submitter.register_files_sparse(nfds).unwrap();

        let nentries = 2;
        let bgid = 0;
        let buf_capacity = pagesize();
        let mut buf_ring = IouBufRing::new(2, 0, buf_capacity as u32).unwrap();
        buf_ring.register(&mut submitter).unwrap();

        // (1) `accept` (direct)
        let sock_fd = Fd(server_listener.as_raw_fd());
        let mut sock_addr_storage: libc::sockaddr = unsafe { mem::zeroed() };
        let mut sock_addr_len: libc::socklen_t = 0;
        let user_data =
            UserData::new(cid, opcode::Accept::CODE, sock_fd.0 as i32);
        let sqe = opcode::Accept::new(
            sock_fd,
            &mut sock_addr_storage as _,
            &mut sock_addr_len as _,
        )
        .flags(libc::MSG_WAITALL)
        .build()
        .flags(Flags::IO_LINK | Flags::SKIP_SUCCESS)
        .user_data(user_data.to_u64());
        unsafe { sq.push(&sqe).unwrap() };

        // // (3/5) `send` "Hello"
        // let user_data =
        //     UserData::new(cid, opcode::Send::CODE, sock_fd.0 as i32);
        // let send_buf = b"Hello";
        // let sqe = opcode::Send::new(
        //     sock_fd,
        //     send_buf.as_ptr(),
        //     send_buf.len() as u32,
        // )
        // .flags(libc::MSG_WAITALL)
        // .build()
        // .flags(Flags::IO_LINK | Flags::SKIP_SUCCESS)
        // .user_data(user_data.to_u64());
        // unsafe { sq.push(&sqe).unwrap() };
        //
        // // (4/5) `send` ", world!"
        // let user_data =
        //     UserData::new(cid, opcode::Send::CODE, sock_fd.0 as i32);
        // let send_buf = b", world!";
        // // let sqe = opcode::Send::new(Fixed(123), send_buf.as_ptr(), send_buf.len() as u32)
        // let sqe = opcode::Send::new(
        //     sock_fd,
        //     send_buf.as_ptr(),
        //     send_buf.len() as u32,
        // )
        // .flags(libc::MSG_WAITALL)
        // .build()
        // .flags(Flags::IO_HARDLINK | Flags::SKIP_SUCCESS)
        // .user_data(user_data.to_u64());
        // unsafe { sq.push(&sqe).unwrap() };
        //
        // // (5/5) `close`
        // let user_data =
        //     UserData::new(cid, opcode::Close::CODE, sock_fd.0 as i32);
        // let sqe = opcode::Close::new(sock_fd)
        //     .build()
        //     .user_data(user_data.to_u64());
        // unsafe { sq.push(&sqe).unwrap() };
        //
        // // // (5/5) `shutdown`
        // // let user_data = UserData::new(cid, opcode::Shutdown::CODE, sock_fd.0 as i32);
        // // let sqe = opcode::Shutdown::new(sock_fd, libc::SHUT_WR)
        // //     .build()
        // //     .user_data(user_data.to_u64());
        // // unsafe { sq.push(&sqe).unwrap() };
        //
        // // Submit all the requests and wait for completions
        // sq.sync();
        //
        // submitter.submit_and_wait(1).unwrap();
        // cq.sync();
        //
        // server.join().unwrap();
        //
        // for cqe in &mut cq {
        //     dbg!(&cqe);
        //     let _ = dbg!(cqe.result_ok());
        //     let _ = dbg!(cqe.flags());
        //     dbg!(UserData::from_u64(cqe.user_data()));
        // }

        buf_ring.unregister(&mut submitter).unwrap();
    }

    trait CqeEntryExt {
        fn result_ok(&self) -> io::Result<i32>;

        #[inline]
        fn raw_fd(&self) -> io::Result<RawFd> {
            self.result_ok()
        }

        // #[inline]
        // unsafe fn owned_fd(&self) -> io::Result<OwnedFd> {
        //     self.raw_fd().map(|fd| unsafe { OwnedFd::from_raw_fd(fd) })
        // }
    }

    impl CqeEntryExt for io_uring::cqueue::Entry {
        #[inline]
        fn result_ok(&self) -> io::Result<i32> {
            if self.result() >= 0 {
                Ok(self.result())
            } else {
                Err(io::Error::from_raw_os_error(-self.result()))
            }
        }
    }
}
