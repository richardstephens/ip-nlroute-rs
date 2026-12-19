use crate::NetlinkRouteHandle;
use crate::addr::delete_response::AddrDeleteResponse;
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

/// Deletes an IPv4 address from an interface, mirroring
/// `ip addr del <ip>/<prefix_len> dev <ifname>`.
///
/// The kernel matches on the local IP, prefix length, and interface index,
/// ignoring address scope (so `host` and `link` addresses can also be removed).
/// For peer addresses, the kernel checks whether `ip` falls within the peer's
/// subnet (`ifa_address / prefix_len`), so a peer address in the same subnet
/// will still match, while one with a peer outside that subnet (such as a `/32`
/// point-to-point peer) will not.
///
/// Note that if `net.ipv4.conf.<dev>.promote_secondaries` is disabled, deleting
/// a primary address also causes the kernel to drop secondary addresses in the
/// same subnet.
#[derive(Debug, Clone)]
#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
pub struct AddrDeleteRequest {
    if_index: u32,
    ip: Ipv4Addr,
    prefix_len: u8,
}

impl AddrDeleteRequest {
    /// Targets the interface with the given name.
    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn for_ifname(_ifname: &str, _ip: Ipv4Addr, _prefix_len: u8) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    /// Targets the interface with the given name.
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

    /// Targets the interface with the given index.
    pub fn for_index(if_index: u32, ip: Ipv4Addr, prefix_len: u8) -> Self {
        AddrDeleteRequest {
            if_index,
            ip,
            prefix_len,
        }
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<AddrDeleteResponse, Error> {
        Err(Error::NotImplemented)
    }

    /// Sends the deletion request to the kernel.
    ///
    /// Returns an error if `prefix_len` exceeds 32 or if no matching address
    /// exists on the interface.
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<AddrDeleteResponse, Error> {
        if self.prefix_len > 32 {
            return Err(Error::InvalidPrefixLength {
                prefix_len: self.prefix_len,
                max: 32,
            });
        }

        let mut attrs = RtBuffer::<Ifa, Buffer>::new();
        // Send both IFA_LOCAL and IFA_ADDRESS (matching iproute2): inet_rtm_deladdr
        // only checks ifa_prefixlen when IFA_ADDRESS is present.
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
            .send(Rtm::Deladdr, NlmF::ACK, NlPayload::Payload(ifaddrmsg))
            .map_err(|e| Error::Send(Box::new(e)))?;

        for response in recv {
            response.map_err(|e| Error::Receive(Box::new(e)))?;
        }

        Ok(AddrDeleteResponse {
            if_index: self.if_index,
        })
    }
}
