use crate::NetlinkRouteHandle;
use crate::error::Error;
use crate::route::add_response::RouteAddResponse;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::interface::resolve_ifname;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::{
    consts::nl::NlmF,
    consts::rtnl::{RtAddrFamily, RtScope, RtTable, Rta, Rtm, Rtn, Rtprot},
    nl::NlPayload,
    router::synchronous::NlRouterReceiverHandle,
    rtnl::{RtattrBuilder, Rtmsg, RtmsgBuilder},
    types::{Buffer, RtBuffer},
};
use std::net::Ipv4Addr;

/// Adds an IPv4 route to the main routing table, mirroring `ip route add`.
///
/// Uses `RT_TABLE_MAIN`, `RTPROT_BOOT`, `RT_SCOPE_UNIVERSE`, and
/// `RTN_UNICAST`. Sends `NLM_F_CREATE | NLM_F_EXCL`, so the kernel rejects
/// duplicate routes with `EEXIST`.
#[derive(Debug, Clone)]
#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
pub struct RouteAddRequest {
    dst: Option<Ipv4Addr>,
    dst_prefix_len: u8,
    gateway: Option<Ipv4Addr>,
    oif: Option<u32>,
    metric: Option<u32>,
}

impl RouteAddRequest {
    pub fn default_route() -> Self {
        RouteAddRequest {
            dst: None,
            dst_prefix_len: 0,
            gateway: None,
            oif: None,
            metric: None,
        }
    }

    pub fn new(dst: Ipv4Addr, dst_prefix_len: u8) -> Self {
        RouteAddRequest {
            dst: Some(dst),
            dst_prefix_len,
            gateway: None,
            oif: None,
            metric: None,
        }
    }

    pub fn gateway(mut self, gateway: Ipv4Addr) -> Self {
        self.gateway = Some(gateway);
        self
    }

    pub fn oif(mut self, if_index: u32) -> Self {
        self.oif = Some(if_index);
        self
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn oif_ifname(self, _ifname: &str) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn oif_ifname(self, ifname: &str) -> Result<Self, Error> {
        Ok(self.oif(resolve_ifname(ifname)?))
    }

    pub fn metric(mut self, metric: u32) -> Self {
        self.metric = Some(metric);
        self
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<RouteAddResponse, Error> {
        Err(Error::NotImplemented)
    }

    /// Sends the `RTM_NEWROUTE` request to the kernel.
    ///
    /// Returns `Error::InvalidPrefixLength` if `dst_prefix_len` exceeds 32, or
    /// `Error::Receive` with `EEXIST` if an identical route already exists.
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<RouteAddResponse, Error> {
        if self.dst_prefix_len > 32 {
            return Err(Error::InvalidPrefixLength {
                prefix_len: self.dst_prefix_len,
                max: 32,
            });
        }

        let mut attrs = RtBuffer::<Rta, Buffer>::new();
        if let Some(dst) = self.dst {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Dst)
                    .rta_payload(&dst.octets()[..])
                    .build()?,
            );
        }
        if let Some(gateway) = self.gateway {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Gateway)
                    .rta_payload(&gateway.octets()[..])
                    .build()?,
            );
        }
        if let Some(metric) = self.metric {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Priority)
                    .rta_payload(metric)
                    .build()?,
            );
        }
        if let Some(oif) = self.oif {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Oif)
                    .rta_payload(oif)
                    .build()?,
            );
        }

        let rtmsg = RtmsgBuilder::default()
            .rtm_family(RtAddrFamily::Inet)
            .rtm_dst_len(self.dst_prefix_len)
            .rtm_src_len(0)
            .rtm_tos(0)
            .rtm_table(RtTable::Main)
            .rtm_protocol(Rtprot::Boot)
            .rtm_scope(RtScope::Universe)
            .rtm_type(Rtn::Unicast)
            .rtattrs(attrs)
            .build()?;

        let recv: NlRouterReceiverHandle<Rtm, Rtmsg> = h
            .rtnl
            .send(
                Rtm::Newroute,
                NlmF::CREATE | NlmF::EXCL | NlmF::ACK,
                NlPayload::Payload(rtmsg),
            )
            .map_err(|e| Error::Send(Box::new(e)))?;

        for response in recv {
            response.map_err(|e| Error::Receive(Box::new(e)))?;
        }

        Ok(RouteAddResponse)
    }
}
