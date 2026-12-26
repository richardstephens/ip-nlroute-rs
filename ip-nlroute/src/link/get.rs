use crate::NetlinkRouteHandle;
use crate::error::Error;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::link::get_response::Link;
use crate::link::get_response::LinkGetResponse;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::interface::resolve_ifname;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::{
    attr::Attribute,
    consts::{
        nl::NlmF,
        rtnl::{Ifla, IflaInfo, RtAddrFamily, Rtm},
    },
    nl::{NlPayload, Nlmsghdr},
    router::synchronous::NlRouterReceiverHandle,
    rtnl::{Ifinfomsg, IfinfomsgBuilder},
};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use std::collections::BTreeMap;

#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
pub struct LinkGetRequest {
    if_index: Option<u32>,
}

impl LinkGetRequest {
    /// Request all links.
    pub fn all() -> Self {
        LinkGetRequest { if_index: None }
    }

    /// Request a single link by name.
    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn for_ifname(_ifname: &str) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    /// Request a single link by name.
    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn for_ifname(ifname: &str) -> Result<Self, Error> {
        Ok(LinkGetRequest {
            if_index: Some(resolve_ifname(ifname)?),
        })
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<LinkGetResponse, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<LinkGetResponse, Error> {
        let ifinfomsg = IfinfomsgBuilder::default()
            .ifi_family(RtAddrFamily::Unspecified)
            .build()?;

        let recv: NlRouterReceiverHandle<Rtm, Ifinfomsg> = h
            .rtnl
            .send(Rtm::Getlink, NlmF::DUMP, NlPayload::Payload(ifinfomsg))
            .map_err(|e| Error::Send(Box::new(e)))?;

        let mut links = BTreeMap::new();

        for response in recv {
            let header: Nlmsghdr<Rtm, Ifinfomsg> =
                response.map_err(|e| Error::Receive(Box::new(e)))?;
            if let NlPayload::Payload(p) = header.nl_payload() {
                if header.nl_type() != &Rtm::Newlink {
                    return Err(Error::UnexpectedNlType {
                        expected: format!("{:?}", Rtm::Newlink),
                        actual: format!("{:?}", header.nl_type()),
                    });
                }

                let if_index = *p.ifi_index() as u32;

                // When filtering to a single interface, skip the rest.
                if let Some(want) = self.if_index
                    && want != if_index
                {
                    continue;
                }

                links.insert(if_index, parse_link(p)?);
            }
        }

        Ok(LinkGetResponse { links })
    }
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
pub(crate) fn parse_link(p: &Ifinfomsg) -> Result<Link, Error> {
    use nix::net::if_::if_indextoname;

    let if_index = *p.ifi_index() as u32;
    // `ifi_type` is the ARPHRD_* hardware type; recover the raw
    // value (neli's Arphrd enum omits some, e.g. WiFi) and map it.
    let hw_type = crate::link::get_response::LinkType::from(u16::from(*p.ifi_type()));
    let flags = (*p.ifi_flags()).into();

    let mut if_name = None;
    let mut mtu = None;
    let mut address = None;
    let mut broadcast = None;
    let mut master = None;
    let mut kind = None;
    let mut operstate = None;

    for rtattr in p.rtattrs().iter() {
        match *rtattr.rta_type() {
            Ifla::Ifname => if_name = Some(crate::util::mappers::ip::rtattr_to_string(rtattr)?),
            Ifla::Mtu => mtu = Some(rtattr_to_u32(rtattr, "link MTU")?),
            Ifla::Address => address = Some(rtattr_to_hwaddr(rtattr)),
            Ifla::Broadcast => broadcast = Some(rtattr_to_hwaddr(rtattr)),
            Ifla::Master => master = Some(rtattr_to_u32(rtattr, "master index")?),
            Ifla::Linkinfo => kind = rtattr_to_kind(rtattr),
            Ifla::Operstate => {
                operstate = Some(
                    rtattr
                        .get_payload_as::<u8>()
                        .map(crate::link::get_response::LinkOperState::from)
                        .map_err(|e| Error::Deserialise {
                            what: "link operstate",
                            source: Box::new(e),
                        })?,
                );
            }
            _ => {}
        }
    }

    let master_name =
        master.and_then(|idx| if_indextoname(idx).ok().and_then(|n| n.into_string().ok()));

    Ok(Link {
        if_index,
        if_name,
        hw_type,
        flags,
        mtu,
        address,
        broadcast,
        master,
        master_name,
        kind,
        operstate,
    })
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
fn rtattr_to_u32(
    rtattr: &neli::rtnl::Rtattr<Ifla, neli::types::Buffer>,
    what: &'static str,
) -> Result<u32, Error> {
    rtattr
        .get_payload_as::<u32>()
        .map_err(|e| Error::Deserialise {
            what,
            source: Box::new(e),
        })
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
fn rtattr_to_hwaddr(
    rtattr: &neli::rtnl::Rtattr<Ifla, neli::types::Buffer>,
) -> crate::link::get_response::HwAddr {
    crate::link::get_response::HwAddr(rtattr.payload().as_ref().to_vec())
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
fn rtattr_to_kind(rtattr: &neli::rtnl::Rtattr<Ifla, neli::types::Buffer>) -> Option<String> {
    let handle = rtattr.get_attr_handle::<IflaInfo>().ok()?;
    let kind_attr = handle.get_attribute(IflaInfo::Kind)?;
    crate::util::mappers::ip::rtattr_to_string(kind_attr).ok()
}

#[cfg(all(test, target_os = "linux", feature = "netlink"))]
mod tests {
    use super::*;
    use neli::rtnl::RtattrBuilder;
    use neli::types::{Buffer, RtBuffer};

    fn make_linkinfo_with_kind(payload: &[u8]) -> neli::rtnl::Rtattr<Ifla, Buffer> {
        let mut info = RtBuffer::<IflaInfo, Buffer>::new();
        info.push(
            RtattrBuilder::default()
                .rta_type(IflaInfo::Kind)
                .rta_payload(payload)
                .build()
                .unwrap(),
        );
        RtattrBuilder::default()
            .rta_type(Ifla::Linkinfo)
            .rta_payload(info)
            .build()
            .unwrap()
    }

    #[test]
    fn rtattr_to_kind_parses_nul_terminated_kind() {
        assert_eq!(
            rtattr_to_kind(&make_linkinfo_with_kind(b"bridge\0")).as_deref(),
            Some("bridge")
        );
        assert_eq!(
            rtattr_to_kind(&make_linkinfo_with_kind(b"dummy\0")).as_deref(),
            Some("dummy")
        );

        let empty_linkinfo = RtattrBuilder::default()
            .rta_type(Ifla::Linkinfo)
            .rta_payload(RtBuffer::<IflaInfo, Buffer>::new())
            .build()
            .unwrap();
        assert_eq!(rtattr_to_kind(&empty_linkinfo), None);
    }

    #[test]
    fn rtattr_to_kind_handles_empty_and_unterminated_kind() {
        assert_eq!(
            rtattr_to_kind(&make_linkinfo_with_kind(b"")).as_deref(),
            Some("")
        );
        assert_eq!(
            rtattr_to_kind(&make_linkinfo_with_kind(b"bridge")).as_deref(),
            Some("bridge")
        );
        assert_eq!(
            rtattr_to_kind(&make_linkinfo_with_kind(b"bridge\0junk")).as_deref(),
            Some("bridge")
        );
    }
}
