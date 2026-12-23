use crate::NetlinkRouteHandle;
use crate::error::Error;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::route::RouteScope;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::route::delete::RouteDeleteRequest;
use crate::route::flush_response::RouteFlushResponse;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::route::get::RouteGetRequest;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::interface::resolve_ifname;

/// Flushes every IPv4 main-table route through an interface, including the
/// connected route, mirroring `ip route flush dev <ifname>`.
///
/// Non-main routing tables and IPv6 routes remain untouched. Routes that
/// disappear concurrently (`ESRCH`) are skipped without failing the flush.
#[derive(Debug, Clone)]
#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
pub struct RouteFlushRequest {
    if_index: u32,
}

impl RouteFlushRequest {
    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn for_ifname(_ifname: &str) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn for_ifname(ifname: &str) -> Result<Self, Error> {
        Ok(Self::for_index(resolve_ifname(ifname)?))
    }

    pub fn for_index(if_index: u32) -> Self {
        RouteFlushRequest { if_index }
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<RouteFlushResponse, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<RouteFlushResponse, Error> {
        let mut routes = RouteGetRequest::for_index(self.if_index).send(h)?.routes;

        // Delete single-hop non-link routes before multipath routes so Linux
        // fib_nh_match does not match a single-hop sibling when deleting an
        // ECMP route, and delete connected link routes last.
        routes.sort_by_key(|r| (r.scope == RouteScope::Link, r.is_multipath()));

        let mut routes_flushed: usize = 0;
        for route in &routes {
            if RouteDeleteRequest::for_route(route)?.send_inner(h, true)? {
                routes_flushed += 1;
            }
        }

        Ok(RouteFlushResponse { routes_flushed })
    }
}
