use crate::NetlinkRouteHandle;
use crate::addr::flush_response::AddrFlushResponse;
use crate::error::Error;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::interface::resolve_ifname;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::{
    consts::nl::NlmF,
    consts::rtnl::{IfaF, RtAddrFamily, RtScope, Rtm},
    err::RouterError,
    nl::NlPayload,
    router::synchronous::NlRouterReceiverHandle,
    rtnl::{Ifaddrmsg, IfaddrmsgBuilder},
};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use nix::errno::Errno;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
enum PermanenceFilter {
    Permanent,
    Dynamic,
}

/// Flushes all IPv4 addresses from an interface
#[derive(Debug, Clone)]
#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
pub struct AddrFlushRequest {
    if_index: u32,
    permanence: Option<PermanenceFilter>,
}

impl AddrFlushRequest {
    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn for_ifname(_ifname: &str) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn for_ifname(ifname: &str) -> Result<Self, Error> {
        Ok(Self::for_index(resolve_ifname(ifname)?))
    }

    pub fn for_index(if_index: u32) -> Self {
        AddrFlushRequest {
            if_index,
            permanence: None,
        }
    }

    pub fn permanent(mut self) -> Self {
        self.permanence = Some(PermanenceFilter::Permanent);
        self
    }

    pub fn dynamic(mut self) -> Self {
        self.permanence = Some(PermanenceFilter::Dynamic);
        self
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<AddrFlushResponse, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<AddrFlushResponse, Error> {
        let mut addresses_flushed: usize = 0;

        let ifaddrmsg = IfaddrmsgBuilder::default()
            .ifa_family(RtAddrFamily::Inet)
            .ifa_prefixlen(0)
            .ifa_scope(RtScope::Universe)
            .ifa_index(self.if_index)
            .build()?;

        let recv: NlRouterReceiverHandle<Rtm, Ifaddrmsg> = h
            .rtnl
            .send(Rtm::Getaddr, NlmF::DUMP, NlPayload::Payload(ifaddrmsg))
            .map_err(|e| Error::Send(Box::new(e)))?;

        let mut to_delete: Vec<Ifaddrmsg> = vec![];

        for response in recv {
            let header = response.map_err(|e| Error::Receive(Box::new(e)))?;
            if let NlPayload::Payload(p) = header.nl_payload() {
                if header.nl_type() != &Rtm::Newaddr {
                    return Err(Error::UnexpectedNlType {
                        expected: format!("{:?}", Rtm::Newaddr),
                        actual: format!("{:?}", header.nl_type()),
                    });
                }
                if *p.ifa_index() == self.if_index {
                    let is_permanent = p.ifa_flags().contains(IfaF::PERMANENT);
                    let matches = match self.permanence {
                        None => true,
                        Some(PermanenceFilter::Permanent) => is_permanent,
                        Some(PermanenceFilter::Dynamic) => !is_permanent,
                    };
                    if matches {
                        to_delete.push(p.clone());
                    }
                } else {
                    return Err(Error::InvalidDataInResponse {
                        reason: "received ifindex violating filter",
                    });
                }
            }
        }

        // Delete secondary addresses before primaries
        to_delete.sort_by_key(|msg| !msg.ifa_flags().contains(IfaF::SECONDARY));

        for addr_msg in to_delete {
            let recv: NlRouterReceiverHandle<Rtm, Ifaddrmsg> = h
                .rtnl
                .send(Rtm::Deladdr, NlmF::ACK, NlPayload::Payload(addr_msg))
                .map_err(|e| Error::Send(Box::new(e)))?;

            let mut deleted = true;
            for response in recv {
                match response {
                    Ok(_) => {}
                    Err(RouterError::Nlmsgerr(ref nlerr))
                        if *nlerr.error() == -(Errno::EADDRNOTAVAIL as i32) =>
                    {
                        // Address was already gone (e.g. removed concurrently or
                        // cascaded from a primary deletion); keep flushing the rest.
                        deleted = false;
                    }
                    Err(e) => return Err(Error::Receive(Box::new(e))),
                }
            }

            if deleted {
                addresses_flushed += 1;
            }
        }

        Ok(AddrFlushResponse { addresses_flushed })
    }
}
