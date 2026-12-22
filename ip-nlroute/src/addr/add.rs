use crate::NetlinkRouteHandle;
use crate::addr::add_response::AddrAddResponse;
use crate::error::Error;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::interface::resolve_ifname;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::{
    consts::nl::NlmF,
    consts::rtnl::{Ifa, RtAddrFamily, RtScope, Rtm},
    nl::NlPayload,
    router::synchronous::NlRouterReceiverHandle,
    rtnl::{Ifaddrmsg, IfaddrmsgBuilder, RtattrBuilder},
    types::{Buffer, RtBuffer},
};
use std::net::Ipv4Addr;

/// Adds an IPv4 address to an interface, mirroring
/// `ip addr add <ip>/<prefix_len> dev <ifname>`.
///
/// Sends `IFA_LOCAL` and `IFA_ADDRESS` with `RT_SCOPE_UNIVERSE` and omits
/// `IFA_BROADCAST`. Uses `NLM_F_CREATE | NLM_F_EXCL`, so the kernel rejects
/// duplicates with `EEXIST`.
#[derive(Debug, Clone)]
#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
pub struct AddrAddRequest {
    if_index: u32,
    ip: Ipv4Addr,
    prefix_len: u8,
}

impl AddrAddRequest {
    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn for_ifname(_ifname: &str, _ip: Ipv4Addr, _prefix_len: u8) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn for_ifname(ifname: &str, ip: Ipv4Addr, prefix_len: u8) -> Result<Self, Error> {
        if prefix_len > 32 {
            return Err(Error::InvalidPrefixLength {
                prefix_len,
                max: 32,
            });
        }
        Ok(Self::for_index(resolve_ifname(ifname)?, ip, prefix_len))
    }

    pub fn for_index(if_index: u32, ip: Ipv4Addr, prefix_len: u8) -> Self {
        AddrAddRequest {
            if_index,
            ip,
            prefix_len,
        }
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<AddrAddResponse, Error> {
        Err(Error::NotImplemented)
    }

    /// Sends the `RTM_NEWADDR` request to the kernel.
    ///
    /// Returns `Error::InvalidPrefixLength` if `prefix_len` exceeds 32, or
    /// `Error::Receive` with `EEXIST` if the address already exists on the
    /// interface.
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<AddrAddResponse, Error> {
        if self.prefix_len > 32 {
            return Err(Error::InvalidPrefixLength {
                prefix_len: self.prefix_len,
                max: 32,
            });
        }

        let mut attrs = RtBuffer::<Ifa, Buffer>::new();
        for rta_type in [Ifa::Local, Ifa::Address] {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(rta_type)
                    .rta_payload(&self.ip.octets()[..])
                    .build()?,
            );
        }

        let ifaddrmsg = IfaddrmsgBuilder::default()
            .ifa_family(RtAddrFamily::Inet)
            .ifa_prefixlen(self.prefix_len)
            .ifa_scope(RtScope::Universe)
            .ifa_index(self.if_index)
            .rtattrs(attrs)
            .build()?;

        let recv: NlRouterReceiverHandle<Rtm, Ifaddrmsg> = h
            .rtnl
            .send(
                Rtm::Newaddr,
                NlmF::CREATE | NlmF::EXCL | NlmF::ACK,
                NlPayload::Payload(ifaddrmsg),
            )
            .map_err(|e| Error::Send(Box::new(e)))?;

        for response in recv {
            response.map_err(|e| Error::Receive(Box::new(e)))?;
        }

        Ok(AddrAddResponse {
            if_index: self.if_index,
        })
    }
}
