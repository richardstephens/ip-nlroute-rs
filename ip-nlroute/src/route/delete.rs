use crate::NetlinkRouteHandle;
use crate::error::Error;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::route::RouteMatchAttrs;
use crate::route::delete_response::RouteDeleteResponse;
use crate::route::{Route, RouteProtocol, RouteScope, RouteType};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::interface::resolve_ifname;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::{
    consts::nl::NlmF,
    consts::rtnl::{RtAddrFamily, RtTable, Rta, Rtm},
    err::RouterError,
    nl::NlPayload,
    router::synchronous::NlRouterReceiverHandle,
    rtnl::{RtattrBuilder, Rtmsg, RtmsgBuilder},
    types::{Buffer, RtBuffer},
};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use nix::errno::Errno;
use std::fmt;
use std::net::Ipv4Addr;

/// Deletes an IPv4 route from the main routing table.
#[derive(Clone)]
pub struct RouteDeleteRequest {
    dst: Option<Ipv4Addr>,
    dst_prefix_len: u8,
    tos: u8,
    gateway: Option<Ipv4Addr>,
    prefsrc: Option<Ipv4Addr>,
    oif: Option<u32>,
    protocol: RouteProtocol,
    scope: RouteScope,
    route_type: RouteType,
    metric: Option<u32>,
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    match_attrs: RouteMatchAttrs,
}

impl fmt::Debug for RouteDeleteRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RouteDeleteRequest")
            .field("dst", &self.dst)
            .field("dst_prefix_len", &self.dst_prefix_len)
            .field("tos", &self.tos)
            .field("gateway", &self.gateway)
            .field("prefsrc", &self.prefsrc)
            .field("oif", &self.oif)
            .field("protocol", &self.protocol)
            .field("scope", &self.scope)
            .field("route_type", &self.route_type)
            .field("metric", &self.metric)
            .finish()
    }
}

impl RouteDeleteRequest {
    /// Builds a deletion request from a [`Route`] returned by
    /// [`RouteGetRequest`](crate::route::get::RouteGetRequest).
    ///
    /// Preserves the route's interface index, TOS, and any multipath, nexthop
    /// ID, or metrics attributes alongside its standard fields.
    ///
    /// Note that Linux `RTM_DELROUTE` treats omitted (`None`) fields - such as
    /// `metric: None` (metric 0), `gateway: None`, `prefsrc: None`, or
    /// `oif: None` - as wildcards rather than requiring the field to be absent.
    /// If the target route is already gone, or another route with the same
    /// destination, TOS, scope, protocol, and type appears earlier in the
    /// table, a `None` field can still match a route that has a value set.
    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn for_route(_route: &Route) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    /// Builds a deletion request from a [`Route`] returned by
    /// [`RouteGetRequest`](crate::route::get::RouteGetRequest).
    ///
    /// Preserves the route's interface index, TOS, and any multipath, nexthop
    /// ID, or metrics attributes alongside its standard fields.
    ///
    /// Note that Linux `RTM_DELROUTE` treats omitted (`None`) fields - such as
    /// `metric: None` (metric 0), `gateway: None`, `prefsrc: None`, or
    /// `oif: None` - as wildcards rather than requiring the field to be absent.
    /// If the target route is already gone, or another route with the same
    /// destination, TOS, scope, protocol, and type appears earlier in the
    /// table, a `None` field can still match a route that has a value set.
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn for_route(route: &Route) -> Result<Self, Error> {
        if route.dst_prefix_len > 32 {
            return Err(Error::InvalidPrefixLength {
                prefix_len: route.dst_prefix_len,
                max: 32,
            });
        }
        let oif = match route.oif {
            Some(idx) => Some(idx),
            None => route.oif_name.as_deref().map(resolve_ifname).transpose()?,
        };
        Ok(RouteDeleteRequest {
            dst: route.dst,
            dst_prefix_len: route.dst_prefix_len,
            tos: route.tos,
            gateway: route.gateway,
            prefsrc: route.prefsrc,
            oif,
            protocol: route.protocol,
            scope: route.scope,
            route_type: route.route_type,
            metric: route.metric,
            match_attrs: route.match_attrs.clone(),
        })
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<RouteDeleteResponse, Error> {
        Err(Error::NotImplemented)
    }

    /// Sends the deletion request to the kernel.
    ///
    /// Returns an error if no matching route exists in the main table.
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<RouteDeleteResponse, Error> {
        self.send_inner(h, false)?;
        Ok(RouteDeleteResponse)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub(crate) fn send_inner(
        &self,
        h: &mut NetlinkRouteHandle,
        ignore_missing: bool,
    ) -> Result<bool, Error> {
        // Raw RTA_* constants not unconditionally exposed by neli.
        const RTA_VIA: u16 = 18;
        const RTA_ENCAP_TYPE: u16 = 21;
        const RTA_ENCAP: u16 = 22;
        const RTA_NH_ID: u16 = 30;

        let mut attrs = RtBuffer::<Rta, Buffer>::new();

        if let Some(dst) = self.dst {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Dst)
                    .rta_payload(&dst.octets()[..])
                    .build()?,
            );
        }
        if let Some(prefsrc) = self.prefsrc {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Prefsrc)
                    .rta_payload(&prefsrc.octets()[..])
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
        if let Some(ref metrics) = self.match_attrs.metrics {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Metrics)
                    .rta_payload(metrics.as_slice())
                    .build()?,
            );
        }

        // In Linux rtm_to_fib_config(), RTA_NH_ID is mutually exclusive with
        // inline nexthop attributes (OIF, gateway, via, multipath, flow, encap),
        // and multipath routes carry their nexthops inside RTA_MULTIPATH.
        if let Some(nh_id) = self.match_attrs.nh_id {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::from(RTA_NH_ID))
                    .rta_payload(nh_id)
                    .build()?,
            );
        } else if let Some(ref multipath) = self.match_attrs.multipath {
            attrs.push(
                RtattrBuilder::default()
                    .rta_type(Rta::Multipath)
                    .rta_payload(multipath.as_slice())
                    .build()?,
            );
        } else {
            if let Some(gateway) = self.gateway {
                attrs.push(
                    RtattrBuilder::default()
                        .rta_type(Rta::Gateway)
                        .rta_payload(&gateway.octets()[..])
                        .build()?,
                );
            } else if let Some(ref via) = self.match_attrs.via {
                attrs.push(
                    RtattrBuilder::default()
                        .rta_type(Rta::from(RTA_VIA))
                        .rta_payload(via.as_slice())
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
            if let Some(flow) = self.match_attrs.flow {
                attrs.push(
                    RtattrBuilder::default()
                        .rta_type(Rta::Flow)
                        .rta_payload(flow)
                        .build()?,
                );
            }
            if let Some(encap_type) = self.match_attrs.encap_type {
                attrs.push(
                    RtattrBuilder::default()
                        .rta_type(Rta::from(RTA_ENCAP_TYPE))
                        .rta_payload(encap_type)
                        .build()?,
                );
            }
            if let Some(ref encap) = self.match_attrs.encap {
                attrs.push(
                    RtattrBuilder::default()
                        .rta_type(Rta::from(RTA_ENCAP))
                        .rta_payload(encap.as_slice())
                        .build()?,
                );
            }
        }

        let rtmsg = RtmsgBuilder::default()
            .rtm_family(RtAddrFamily::Inet)
            .rtm_dst_len(self.dst_prefix_len)
            .rtm_src_len(0)
            .rtm_tos(self.tos)
            .rtm_table(RtTable::Main)
            .rtm_protocol(self.protocol.into())
            .rtm_scope(self.scope.into())
            .rtm_type(self.route_type.into())
            .rtattrs(attrs)
            .build()?;

        let recv: NlRouterReceiverHandle<Rtm, Rtmsg> = h
            .rtnl
            .send(Rtm::Delroute, NlmF::ACK, NlPayload::Payload(rtmsg))
            .map_err(|e| Error::Send(Box::new(e)))?;

        let mut deleted = true;
        for response in recv {
            match response {
                Ok(_) => {}
                Err(RouterError::Nlmsgerr(ref nlerr))
                    if ignore_missing && *nlerr.error() == -(Errno::ESRCH as i32) =>
                {
                    deleted = false;
                }
                Err(e) => return Err(Error::Receive(Box::new(e))),
            }
        }

        Ok(deleted)
    }
}
