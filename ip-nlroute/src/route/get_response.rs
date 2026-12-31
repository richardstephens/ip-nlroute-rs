#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::consts::rtnl::{RtScope, RtmF, Rtn, Rtprot};
use std::fmt;
use std::net::Ipv4Addr;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RouteGetResponse {
    pub routes: Vec<Route>,
}

/// Extra netlink route attributes preserved from `RTM_NEWROUTE` so that
/// [`RouteDeleteRequest`](crate::route::delete::RouteDeleteRequest) can
/// reproduce them accurately in `RTM_DELROUTE`.
#[cfg(all(target_os = "linux", feature = "netlink"))]
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct RouteMatchAttrs {
    pub(crate) nh_id: Option<u32>,
    pub(crate) multipath: Option<Vec<u8>>,
    pub(crate) via: Option<Vec<u8>>,
    pub(crate) metrics: Option<Vec<u8>>,
    pub(crate) flow: Option<u32>,
    pub(crate) encap_type: Option<u16>,
    pub(crate) encap: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Route {
    pub dst: Option<Ipv4Addr>,
    pub dst_prefix_len: u8,
    pub tos: u8,
    pub gateway: Option<Ipv4Addr>,
    pub prefsrc: Option<Ipv4Addr>,
    pub oif: Option<u32>,
    pub oif_name: Option<String>,
    pub protocol: RouteProtocol,
    pub scope: RouteScope,
    pub route_type: RouteType,
    pub metric: Option<u32>,
    pub flags: RouteFlags,
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub(crate) match_attrs: RouteMatchAttrs,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            dst: None,
            dst_prefix_len: 0,
            tos: 0,
            gateway: None,
            prefsrc: None,
            oif: None,
            oif_name: None,
            protocol: RouteProtocol::Unspec,
            scope: RouteScope::Universe,
            route_type: RouteType::Unspec,
            metric: None,
            flags: RouteFlags::default(),
            #[cfg(all(target_os = "linux", feature = "netlink"))]
            match_attrs: RouteMatchAttrs::default(),
        }
    }
}

impl Route {
    pub fn is_default(&self) -> bool {
        self.dst_prefix_len == 0 && self.dst.is_none_or(|d| d == Ipv4Addr::UNSPECIFIED)
    }

    pub fn is_multipath(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "netlink"))]
        {
            self.match_attrs.multipath.is_some()
        }
        #[cfg(not(all(target_os = "linux", feature = "netlink")))]
        {
            false
        }
    }
}

impl fmt::Debug for Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Route")
            .field("dst", &self.dst)
            .field("dst_prefix_len", &self.dst_prefix_len)
            .field("tos", &self.tos)
            .field("gateway", &self.gateway)
            .field("prefsrc", &self.prefsrc)
            .field("oif", &self.oif)
            .field("oif_name", &self.oif_name)
            .field("protocol", &self.protocol)
            .field("scope", &self.scope)
            .field("route_type", &self.route_type)
            .field("metric", &self.metric)
            .field("flags", &self.flags)
            .finish()
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RouteFlags {
    pub dead: bool,
    pub pervasive: bool,
    pub onlink: bool,
    pub offload: bool,
    pub linkdown: bool,
    pub unresolved: bool,
    pub trap: bool,
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<RtmF> for RouteFlags {
    fn from(value: RtmF) -> Self {
        let bits: u32 = value.into();

        // RTNH_F_* constants from linux/rtnetlink.h
        // TODO: these don't seem to appear in neli anywhere - should we submit them?
        const RTNH_F_DEAD: u32 = 1;
        const RTNH_F_PERVASIVE: u32 = 2;
        const RTNH_F_ONLINK: u32 = 4;
        const RTNH_F_OFFLOAD: u32 = 8;
        const RTNH_F_LINKDOWN: u32 = 16;
        const RTNH_F_UNRESOLVED: u32 = 32;
        const RTNH_F_TRAP: u32 = 64;

        RouteFlags {
            dead: bits & RTNH_F_DEAD != 0,
            pervasive: bits & RTNH_F_PERVASIVE != 0,
            onlink: bits & RTNH_F_ONLINK != 0,
            offload: bits & RTNH_F_OFFLOAD != 0,
            linkdown: bits & RTNH_F_LINKDOWN != 0,
            unresolved: bits & RTNH_F_UNRESOLVED != 0,
            trap: bits & RTNH_F_TRAP != 0,
        }
    }
}
impl RouteFlags {
    pub fn as_kernel_flag_names(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        if self.dead {
            flags.push("dead");
        }
        if self.pervasive {
            flags.push("pervasive");
        }
        if self.onlink {
            flags.push("onlink");
        }
        if self.offload {
            flags.push("offload");
        }
        if self.linkdown {
            flags.push("linkdown");
        }
        if self.unresolved {
            flags.push("unresolved");
        }
        if self.trap {
            flags.push("trap");
        }
        flags
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub enum RouteProtocol {
    Unspec,
    Redirect,
    Kernel,
    Boot,
    Static,
    Dhcp,
    #[strum(to_string = "{0}")]
    Other(u8),
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<Rtprot> for RouteProtocol {
    fn from(p: Rtprot) -> Self {
        match p {
            Rtprot::Unspec => RouteProtocol::Unspec,
            Rtprot::Redirect => RouteProtocol::Redirect,
            Rtprot::Kernel => RouteProtocol::Kernel,
            Rtprot::Boot => RouteProtocol::Boot,
            Rtprot::Static => RouteProtocol::Static,
            Rtprot::UnrecognizedConst(16) => RouteProtocol::Dhcp,
            Rtprot::UnrecognizedConst(v) => RouteProtocol::Other(v),
        }
    }
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<RouteProtocol> for Rtprot {
    fn from(p: RouteProtocol) -> Self {
        match p {
            RouteProtocol::Unspec => Rtprot::Unspec,
            RouteProtocol::Redirect => Rtprot::Redirect,
            RouteProtocol::Kernel => Rtprot::Kernel,
            RouteProtocol::Boot => Rtprot::Boot,
            RouteProtocol::Static => Rtprot::Static,
            RouteProtocol::Dhcp => Rtprot::from(16),
            RouteProtocol::Other(v) => Rtprot::from(v),
        }
    }
}

impl From<RouteProtocol> for u8 {
    fn from(value: RouteProtocol) -> Self {
        match value {
            RouteProtocol::Unspec => 0,
            RouteProtocol::Redirect => 1,
            RouteProtocol::Kernel => 2,
            RouteProtocol::Boot => 3,
            RouteProtocol::Static => 4,
            RouteProtocol::Dhcp => 16,
            RouteProtocol::Other(other) => other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub enum RouteScope {
    Universe,
    Site,
    Link,
    Host,
    Nowhere,
    #[strum(to_string = "{0}")]
    Other(u8),
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<RtScope> for RouteScope {
    fn from(s: RtScope) -> Self {
        match s {
            RtScope::Universe => RouteScope::Universe,
            RtScope::Site => RouteScope::Site,
            RtScope::Link => RouteScope::Link,
            RtScope::Host => RouteScope::Host,
            RtScope::Nowhere => RouteScope::Nowhere,
            RtScope::UnrecognizedConst(v) => RouteScope::Other(v),
        }
    }
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<RouteScope> for RtScope {
    fn from(s: RouteScope) -> Self {
        match s {
            RouteScope::Universe => RtScope::Universe,
            RouteScope::Site => RtScope::Site,
            RouteScope::Link => RtScope::Link,
            RouteScope::Host => RtScope::Host,
            RouteScope::Nowhere => RtScope::Nowhere,
            RouteScope::Other(v) => RtScope::from(v),
        }
    }
}

impl From<RouteScope> for u8 {
    fn from(value: RouteScope) -> Self {
        match value {
            RouteScope::Universe => 0,
            RouteScope::Site => 200,
            RouteScope::Link => 253,
            RouteScope::Host => 254,
            RouteScope::Nowhere => 255,
            RouteScope::Other(other) => other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub enum RouteType {
    Unspec,
    Unicast,
    Local,
    Broadcast,
    Anycast,
    Multicast,
    Blackhole,
    Unreachable,
    Prohibit,
    Throw,
    Nat,
    Xresolve,
    #[strum(to_string = "type_{0}")]
    Other(u8),
}
#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<Rtn> for RouteType {
    fn from(value: Rtn) -> Self {
        match value {
            Rtn::Unspec => RouteType::Unspec,
            Rtn::Unicast => RouteType::Unicast,
            Rtn::Local => RouteType::Local,
            Rtn::Broadcast => RouteType::Broadcast,
            Rtn::Anycast => RouteType::Anycast,
            Rtn::Multicast => RouteType::Multicast,
            Rtn::Blackhole => RouteType::Blackhole,
            Rtn::Unreachable => RouteType::Unreachable,
            Rtn::Prohibit => RouteType::Prohibit,
            Rtn::Throw => RouteType::Throw,
            Rtn::Nat => RouteType::Nat,
            Rtn::Xresolve => RouteType::Xresolve,
            Rtn::UnrecognizedConst(v) => RouteType::Other(v),
        }
    }
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<RouteType> for Rtn {
    fn from(value: RouteType) -> Self {
        match value {
            RouteType::Unspec => Rtn::Unspec,
            RouteType::Unicast => Rtn::Unicast,
            RouteType::Local => Rtn::Local,
            RouteType::Broadcast => Rtn::Broadcast,
            RouteType::Anycast => Rtn::Anycast,
            RouteType::Multicast => Rtn::Multicast,
            RouteType::Blackhole => Rtn::Blackhole,
            RouteType::Unreachable => Rtn::Unreachable,
            RouteType::Prohibit => Rtn::Prohibit,
            RouteType::Throw => Rtn::Throw,
            RouteType::Nat => Rtn::Nat,
            RouteType::Xresolve => Rtn::Xresolve,
            RouteType::Other(v) => Rtn::from(v),
        }
    }
}

impl From<RouteType> for u8 {
    fn from(value: RouteType) -> Self {
        match value {
            RouteType::Unspec => 0,
            RouteType::Unicast => 1,
            RouteType::Local => 2,
            RouteType::Broadcast => 3,
            RouteType::Anycast => 4,
            RouteType::Multicast => 5,
            RouteType::Blackhole => 6,
            RouteType::Unreachable => 7,
            RouteType::Prohibit => 8,
            RouteType::Throw => 9,
            RouteType::Nat => 10,
            RouteType::Xresolve => 11,
            RouteType::Other(other) => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_protocol_to_u8() {
        let cases = [
            (RouteProtocol::Unspec, 0),
            (RouteProtocol::Redirect, 1),
            (RouteProtocol::Kernel, 2),
            (RouteProtocol::Boot, 3),
            (RouteProtocol::Static, 4),
            (RouteProtocol::Dhcp, 16),
            (RouteProtocol::Other(42), 42),
        ];
        for (protocol, expected) in cases {
            assert_eq!(u8::from(protocol), expected);
        }
    }

    #[test]
    fn route_scope_to_u8() {
        let cases = [
            (RouteScope::Universe, 0),
            (RouteScope::Site, 200),
            (RouteScope::Link, 253),
            (RouteScope::Host, 254),
            (RouteScope::Nowhere, 255),
            (RouteScope::Other(100), 100),
        ];
        for (scope, expected) in cases {
            assert_eq!(u8::from(scope), expected);
        }
    }

    #[test]
    fn route_type_to_u8() {
        let cases = [
            (RouteType::Unspec, 0),
            (RouteType::Unicast, 1),
            (RouteType::Local, 2),
            (RouteType::Broadcast, 3),
            (RouteType::Anycast, 4),
            (RouteType::Multicast, 5),
            (RouteType::Blackhole, 6),
            (RouteType::Unreachable, 7),
            (RouteType::Prohibit, 8),
            (RouteType::Throw, 9),
            (RouteType::Nat, 10),
            (RouteType::Xresolve, 11),
            (RouteType::Other(99), 99),
        ];
        for (route_type, expected) in cases {
            assert_eq!(u8::from(route_type), expected);
        }
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    #[test]
    fn route_enums_round_trip_with_neli() {
        for raw in 0..=u8::MAX {
            let protocol = RouteProtocol::from(Rtprot::from(raw));
            assert_eq!(u8::from(protocol), raw);
            assert_eq!(u8::from(Rtprot::from(protocol)), raw);

            let scope = RouteScope::from(RtScope::from(raw));
            assert_eq!(u8::from(scope), raw);
            assert_eq!(u8::from(RtScope::from(scope)), raw);

            let route_type = RouteType::from(Rtn::from(raw));
            assert_eq!(u8::from(route_type), raw);
            assert_eq!(u8::from(Rtn::from(route_type)), raw);
        }
    }

    #[test]
    fn route_enums_display_and_flag_names() {
        assert_eq!(RouteProtocol::Kernel.to_string(), "kernel");
        assert_eq!(RouteProtocol::Dhcp.to_string(), "dhcp");
        assert_eq!(RouteProtocol::Other(42).to_string(), "42");

        assert_eq!(RouteScope::Link.to_string(), "link");
        assert_eq!(RouteScope::Host.to_string(), "host");
        assert_eq!(RouteScope::Other(100).to_string(), "100");

        assert_eq!(RouteType::Blackhole.to_string(), "blackhole");
        assert_eq!(RouteType::Unreachable.to_string(), "unreachable");
        assert_eq!(RouteType::Other(99).to_string(), "type_99");

        assert!(RouteFlags::default().as_kernel_flag_names().is_empty());
        let all = RouteFlags {
            dead: true,
            pervasive: true,
            onlink: true,
            offload: true,
            linkdown: true,
            unresolved: true,
            trap: true,
        };
        assert_eq!(
            all.as_kernel_flag_names(),
            vec![
                "dead",
                "pervasive",
                "onlink",
                "offload",
                "linkdown",
                "unresolved",
                "trap",
            ]
        );
    }
}
