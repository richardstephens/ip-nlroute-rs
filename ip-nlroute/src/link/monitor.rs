use crate::error::Error;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::link::get::parse_link;
use crate::link::get_response::Link;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::{
    FromBytes,
    consts::rtnl::{Ifla, RtAddrFamily, Rtm},
    nl::{NlPayload, Nlmsghdr},
    rtnl::Ifinfomsg,
};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use nix::{
    errno::Errno,
    poll::{PollFd, PollFlags, PollTimeout, poll},
    sys::socket::{
        AddressFamily, MsgFlags, NetlinkAddr, SockFlag, SockProtocol, SockType, bind, getsockopt,
        recv, recvfrom, setsockopt, socket, sockopt,
    },
};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use std::collections::VecDeque;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use std::io::{Cursor, ErrorKind};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::time::Duration;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use std::time::Instant;

#[cfg(all(target_os = "linux", feature = "netlink"))]
const RTNLGRP_LINK: u32 = 1;
#[cfg(all(target_os = "linux", feature = "netlink"))]
const RECV_BUF_SIZE: usize = 32 * 1024;

/// Link notification received from the `RTNLGRP_LINK` multicast group.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LinkEvent {
    /// A link appeared or changed (`RTM_NEWLINK`).
    New(Link),
    /// A link was removed (`RTM_DELLINK`).
    Delete(Link),
    /// The socket receive buffer overflowed (`ENOBUFS`) and notifications were lost.
    ///
    /// Before returning this event, [`LinkMonitor`] drains and discards any queued
    /// datagrams so the socket is empty and uncongested. Re-dump all links with
    /// [`LinkGetRequest::all`](crate::link::LinkGetRequest::all) to resync state.
    ///
    /// [`LinkMonitor`] remains open and usable after an overflow.
    Overflow,
}

/// Subscribes to `RTNLGRP_LINK` notifications for link additions, changes, and deletions.
///
/// Drops notifications that are not kernel link events:
///
/// - Datagrams whose sender PID is not `0` (non-kernel netlink senders).
/// - Messages whose `ifi_family` is not `AF_UNSPEC` (such as `AF_BRIDGE` bridge-port events).
/// - Wireless extension notifications carrying `IFLA_WIRELESS`.
pub struct LinkMonitor {
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    socket: OwnedFd,
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    buf: Vec<u8>,
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pending: VecDeque<Result<LinkEvent, Error>>,
}

impl LinkMonitor {
    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn open() -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn open() -> Result<Self, Error> {
        let socket = socket(
            AddressFamily::Netlink,
            SockType::Raw,
            SockFlag::SOCK_CLOEXEC,
            SockProtocol::NetlinkRoute,
        )
        .map_err(|e| Error::Io(e.into()))?;
        let addr = NetlinkAddr::new(0, 1 << (RTNLGRP_LINK - 1));
        bind(socket.as_raw_fd(), &addr).map_err(|e| Error::Io(e.into()))?;
        Ok(Self {
            socket,
            buf: vec![0u8; RECV_BUF_SIZE],
            pending: VecDeque::new(),
        })
    }

    /// Sets `SO_RCVBUF` on the netlink socket and returns the effective buffer size.
    ///
    /// Returns [`Error::Io`] with `InvalidInput` if `bytes` is `0` or exceeds `i32::MAX`.
    /// The kernel doubles the requested value for bookkeeping and caps it at
    /// `net.core.rmem_max`; the return value reflects the size reported by `getsockopt`.
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn set_recv_buffer_size(&self, bytes: usize) -> Result<usize, Error> {
        #[cfg(all(target_os = "linux", feature = "netlink"))]
        {
            if bytes == 0 || i32::try_from(bytes).is_err() {
                return Err(Error::Io(std::io::Error::new(
                    ErrorKind::InvalidInput,
                    "receive buffer size must be in 1..=i32::MAX",
                )));
            }
            setsockopt(&self.socket, sockopt::RcvBuf, &bytes).map_err(|e| Error::Io(e.into()))?;
            getsockopt(&self.socket, sockopt::RcvBuf).map_err(|e| Error::Io(e.into()))
        }
        #[cfg(not(all(target_os = "linux", feature = "netlink")))]
        Err(Error::NotImplemented)
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn recv(&mut self) -> Result<LinkEvent, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn recv(&mut self) -> Result<LinkEvent, Error> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return event;
            }
            self.read_datagram()?;
        }
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn recv_timeout(&mut self, _timeout: Duration) -> Result<Option<LinkEvent>, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn recv_timeout(&mut self, timeout: Duration) -> Result<Option<LinkEvent>, Error> {
        if let Some(event) = self.pending.pop_front() {
            return event.map(Some);
        }

        let deadline = Instant::now().checked_add(timeout);

        loop {
            let poll_timeout = compute_poll_timeout(deadline, Instant::now());
            let mut fds = [PollFd::new(self.socket.as_fd(), PollFlags::POLLIN)];
            match poll(&mut fds, poll_timeout) {
                Ok(0) => {
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        return Ok(None);
                    }
                }
                Ok(_) => {
                    self.read_datagram()?;
                    if let Some(event) = self.pending.pop_front() {
                        return event.map(Some);
                    }
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        return Ok(None);
                    }
                }
                Err(Errno::EINTR) => {
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        return Ok(None);
                    }
                }
                Err(e) => return Err(Error::Io(e.into())),
            }
        }
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn try_recv(&mut self) -> Result<Option<LinkEvent>, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn try_recv(&mut self) -> Result<Option<LinkEvent>, Error> {
        if let Some(event) = self.pending.pop_front() {
            return event.map(Some);
        }

        loop {
            let mut fds = [PollFd::new(self.socket.as_fd(), PollFlags::POLLIN)];
            match poll(&mut fds, PollTimeout::ZERO) {
                Ok(0) => return Ok(None),
                Ok(_) => {
                    self.read_datagram()?;
                    if let Some(event) = self.pending.pop_front() {
                        return event.map(Some);
                    }
                }
                Err(Errno::EINTR) => continue,
                Err(e) => return Err(Error::Io(e.into())),
            }
        }
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    fn drain_after_overflow(&mut self) -> Result<(), Error> {
        self.pending.clear();
        let mut discard = [0u8; 1];
        loop {
            match recv(
                self.socket.as_raw_fd(),
                &mut discard,
                MsgFlags::MSG_DONTWAIT,
            ) {
                Ok(_) | Err(Errno::ENOBUFS) | Err(Errno::EINTR) => continue,
                Err(Errno::EAGAIN) => break,
                Err(e) => return Err(Error::Io(e.into())),
            }
        }
        self.pending.push_back(Ok(LinkEvent::Overflow));
        Ok(())
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    fn read_datagram(&mut self) -> Result<(), Error> {
        let (len, addr) = match recvfrom::<NetlinkAddr>(self.socket.as_raw_fd(), &mut self.buf) {
            Ok(res) => res,
            Err(Errno::ENOBUFS) => return self.drain_after_overflow(),
            Err(Errno::EINTR) => return Ok(()),
            Err(e) => return Err(Error::Io(e.into())),
        };

        if !matches!(addr, Some(a) if a.pid() == 0) {
            return Ok(());
        }

        let mut offset = 0usize;
        while offset + 16 <= len {
            let nl_len =
                u32::from_ne_bytes(self.buf[offset..offset + 4].try_into().unwrap()) as usize;
            if nl_len < 16 || offset + nl_len > len {
                break;
            }
            let mut cursor = Cursor::new(&self.buf[offset..offset + nl_len]);
            match Nlmsghdr::<Rtm, Ifinfomsg>::from_bytes(&mut cursor) {
                Ok(header) => {
                    if let NlPayload::Payload(p) = header.nl_payload()
                        && *p.ifi_family() == RtAddrFamily::Unspecified
                        && !p.rtattrs().iter().any(|a| *a.rta_type() == Ifla::Wireless)
                    {
                        match *header.nl_type() {
                            Rtm::Newlink => {
                                self.pending.push_back(parse_link(p).map(LinkEvent::New));
                            }
                            Rtm::Dellink => {
                                self.pending.push_back(parse_link(p).map(LinkEvent::Delete));
                            }
                            _ => {}
                        }
                    }
                }
                Err(e) => self.pending.push_back(Err(Error::Receive(Box::new(e)))),
            }
            let aligned = (nl_len + 3) & !3;
            if aligned == 0 {
                break;
            }
            offset = offset.saturating_add(aligned);
        }

        Ok(())
    }
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
fn compute_poll_timeout(deadline: Option<Instant>, now: Instant) -> PollTimeout {
    let Some(deadline) = deadline else {
        return PollTimeout::NONE;
    };
    if now >= deadline {
        return PollTimeout::ZERO;
    }
    let remaining = deadline - now;
    if remaining.as_millis() == 0 {
        PollTimeout::from(1u16)
    } else {
        PollTimeout::try_from(remaining).unwrap_or(PollTimeout::MAX)
    }
}

#[cfg(all(test, target_os = "linux", feature = "netlink"))]
mod tests {
    use super::*;

    #[test]
    fn compute_poll_timeout_test() {
        let now = Instant::now();

        assert_eq!(i32::from(compute_poll_timeout(None, now)), -1);
        assert_eq!(i32::from(compute_poll_timeout(Some(now), now)), 0);
        assert_eq!(
            i32::from(compute_poll_timeout(
                Some(now + Duration::from_micros(500)),
                now
            )),
            1
        );
        assert_eq!(
            i32::from(compute_poll_timeout(
                Some(now + Duration::from_secs(65)),
                now
            )),
            65_000
        );
        assert_eq!(
            i32::from(compute_poll_timeout(
                Some(now + Duration::from_secs(66)),
                now
            )),
            66_000
        );
        assert_eq!(
            i32::from(compute_poll_timeout(
                Some(now + Duration::from_secs(3600)),
                now
            )),
            3_600_000
        );
        if let Some(far) = now.checked_add(Duration::from_secs(3_000_000)) {
            assert_eq!(i32::from(compute_poll_timeout(Some(far), now)), i32::MAX);
        }
    }
}
