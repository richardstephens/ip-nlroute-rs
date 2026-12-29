use crate::NetlinkRouteHandle;
use crate::error::Error;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::link::HwAddr;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::neighbour::{Neighbour, NeighbourCacheInfo, NeighbourFlags};
use crate::neighbour::{NeighbourGetResponse, NeighbourState};
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::interface::resolve_ifname;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use crate::util::mappers::ip::rtattr_to_ipv4;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::{
    attr::Attribute,
    consts::{
        nl::NlmF,
        rtnl::{Nda, Ntf, Nud, RtAddrFamily, Rtm, Rtn},
    },
    nl::{NlPayload, Nlmsghdr},
    router::synchronous::NlRouterReceiverHandle,
    rtnl::{Ndmsg, NdmsgBuilder, Rtattr},
    types::Buffer,
};
use std::net::Ipv4Addr;

/// Queries IPv4 ARP neighbour entries (`AF_INET`) via `RTM_GETNEIGH`, mirroring
/// `ip -4 neighbour show`.
///
/// Interface, destination, and state filters are applied client-side after the
/// dump. The kernel ignores dump filters unless `NETLINK_GET_STRICT_CHK` is
/// enabled on the netlink socket, which `neli`'s `NlRouter` does not set; see
/// `neigh_dump_info` and `neigh_valid_dump_req` in
/// [net/core/neighbour.c](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/net/core/neighbour.c).
#[derive(Debug, Clone, Default)]
#[cfg_attr(not(all(target_os = "linux", feature = "netlink")), allow(dead_code))]
pub struct NeighbourGetRequest {
    if_index: Option<u32>,
    dst: Option<Ipv4Addr>,
    state: Option<NeighbourState>,
}

impl NeighbourGetRequest {
    pub fn all() -> Self {
        Self::default()
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn for_ifname(_ifname: &str) -> Result<Self, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn for_ifname(ifname: &str) -> Result<Self, Error> {
        Ok(Self::for_index(resolve_ifname(ifname)?))
    }

    pub fn for_index(if_index: u32) -> Self {
        Self {
            if_index: Some(if_index),
            ..Self::default()
        }
    }

    pub fn to(mut self, dst: Ipv4Addr) -> Self {
        self.dst = Some(dst);
        self
    }

    pub fn state(mut self, state: NeighbourState) -> Self {
        self.state = Some(state);
        self
    }

    #[cfg(not(all(target_os = "linux", feature = "netlink")))]
    pub fn send(&self, _h: &mut NetlinkRouteHandle) -> Result<NeighbourGetResponse, Error> {
        Err(Error::NotImplemented)
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    pub fn send(&self, h: &mut NetlinkRouteHandle) -> Result<NeighbourGetResponse, Error> {
        use nix::net::if_::if_indextoname;

        let ndmsg = NdmsgBuilder::default()
            .ndm_family(RtAddrFamily::Inet)
            .ndm_index(0)
            .ndm_state(Nud::empty())
            .ndm_flags(Ntf::empty())
            .ndm_type(Rtn::Unspec)
            .build()?;

        let recv: NlRouterReceiverHandle<Rtm, Ndmsg> = h
            .rtnl
            .send(Rtm::Getneigh, NlmF::DUMP, NlPayload::Payload(ndmsg))
            .map_err(|e| Error::Send(Box::new(e)))?;

        let mut neighbours = Vec::new();

        for response in recv {
            let header: Nlmsghdr<Rtm, Ndmsg> = response.map_err(|e| Error::Receive(Box::new(e)))?;
            if let NlPayload::Payload(p) = header.nl_payload() {
                if header.nl_type() != &Rtm::Newneigh {
                    return Err(Error::UnexpectedNlType {
                        expected: format!("{:?}", Rtm::Newneigh),
                        actual: format!("{:?}", header.nl_type()),
                    });
                }

                if *p.ndm_family() != RtAddrFamily::Inet {
                    continue;
                }

                let Ok(if_index) = u32::try_from(*p.ndm_index()) else {
                    continue;
                };
                if let Some(want) = self.if_index
                    && want != if_index
                {
                    continue;
                }

                let state = NeighbourState::from(*p.ndm_state());
                if let Some(want_state) = self.state
                    && want_state != state
                {
                    continue;
                }

                let flags = NeighbourFlags::from(*p.ndm_flags());

                let mut dst = None;
                let mut lladdr = None;
                let mut probes = None;
                let mut cacheinfo = None;

                for rtattr in p.rtattrs().iter() {
                    match *rtattr.rta_type() {
                        Nda::Dst => dst = Some(rtattr_to_ipv4(rtattr)?),
                        Nda::Lladdr => lladdr = Some(HwAddr(rtattr.payload().as_ref().to_vec())),
                        Nda::Probes => {
                            probes = Some(rtattr.get_payload_as::<u32>().map_err(|e| {
                                Error::Deserialise {
                                    what: "neighbour probes",
                                    source: Box::new(e),
                                }
                            })?);
                        }
                        Nda::Cacheinfo => cacheinfo = Some(rtattr_to_cacheinfo(rtattr)?),
                        _ => {}
                    }
                }

                if let Some(want_dst) = self.dst
                    && dst != Some(want_dst)
                {
                    continue;
                }

                let if_name = if_indextoname(if_index)
                    .ok()
                    .and_then(|n| n.into_string().ok());

                neighbours.push(Neighbour {
                    dst,
                    if_index,
                    if_name,
                    lladdr,
                    state,
                    flags,
                    probes,
                    cacheinfo,
                });
            }
        }

        Ok(NeighbourGetResponse { neighbours })
    }
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
fn rtattr_to_cacheinfo(rtattr: &Rtattr<Nda, Buffer>) -> Result<NeighbourCacheInfo, Error> {
    let bytes: [u8; 16] = rtattr
        .payload()
        .as_ref()
        .try_into()
        .map_err(|e| Error::Deserialise {
            what: "neighbour cacheinfo",
            source: Box::new(e),
        })?;
    Ok(NeighbourCacheInfo {
        confirmed: u32::from_ne_bytes(bytes[0..4].try_into().unwrap()),
        used: u32::from_ne_bytes(bytes[4..8].try_into().unwrap()),
        updated: u32::from_ne_bytes(bytes[8..12].try_into().unwrap()),
        refcnt: u32::from_ne_bytes(bytes[12..16].try_into().unwrap()),
    })
}
