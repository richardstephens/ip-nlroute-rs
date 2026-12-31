use crate::link::HwAddr;
#[cfg(all(target_os = "linux", feature = "netlink"))]
use neli::consts::rtnl::{Ntf, Nud};
use std::net::Ipv4Addr;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NeighbourGetResponse {
    pub neighbours: Vec<Neighbour>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Neighbour {
    pub dst: Option<Ipv4Addr>,
    pub if_index: u32,
    pub if_name: Option<String>,
    pub lladdr: Option<HwAddr>,
    pub state: NeighbourState,
    pub flags: NeighbourFlags,
    pub probes: Option<u32>,
    pub cacheinfo: Option<NeighbourCacheInfo>,
}

/// Neighbour reachability state (`NUD_*`), defined in
/// [include/uapi/linux/neighbour.h](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/include/uapi/linux/neighbour.h).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "UPPERCASE")]
pub enum NeighbourState {
    #[default]
    None,
    Incomplete,
    Reachable,
    Stale,
    Delay,
    Probe,
    Failed,
    Noarp,
    Permanent,
    #[strum(to_string = "{0:#x}")]
    Other(u16),
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<Nud> for NeighbourState {
    fn from(value: Nud) -> Self {
        let bits: u16 = value.into();
        match bits {
            0x00 => NeighbourState::None,
            0x01 => NeighbourState::Incomplete,
            0x02 => NeighbourState::Reachable,
            0x04 => NeighbourState::Stale,
            0x08 => NeighbourState::Delay,
            0x10 => NeighbourState::Probe,
            0x20 => NeighbourState::Failed,
            0x40 => NeighbourState::Noarp,
            0x80 => NeighbourState::Permanent,
            other => NeighbourState::Other(other),
        }
    }
}

impl From<NeighbourState> for u16 {
    fn from(value: NeighbourState) -> Self {
        match value {
            NeighbourState::None => 0x00,
            NeighbourState::Incomplete => 0x01,
            NeighbourState::Reachable => 0x02,
            NeighbourState::Stale => 0x04,
            NeighbourState::Delay => 0x08,
            NeighbourState::Probe => 0x10,
            NeighbourState::Failed => 0x20,
            NeighbourState::Noarp => 0x40,
            NeighbourState::Permanent => 0x80,
            NeighbourState::Other(other) => other,
        }
    }
}

/// Neighbour entry flags (`NTF_*`) defined in
/// [include/uapi/linux/neighbour.h](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/include/uapi/linux/neighbour.h).
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeighbourFlags {
    pub use_flag: bool,
    pub self_flag: bool,
    pub master: bool,
    pub proxy: bool,
    pub ext_learned: bool,
    pub offloaded: bool,
    pub sticky: bool,
    pub router: bool,
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<Ntf> for NeighbourFlags {
    fn from(value: Ntf) -> Self {
        let bits: u8 = value.into();
        const NTF_USE: u8 = 1 << 0;
        const NTF_SELF: u8 = 1 << 1;
        const NTF_MASTER: u8 = 1 << 2;
        const NTF_PROXY: u8 = 1 << 3;
        const NTF_EXT_LEARNED: u8 = 1 << 4;
        const NTF_OFFLOADED: u8 = 1 << 5;
        const NTF_STICKY: u8 = 1 << 6;
        const NTF_ROUTER: u8 = 1 << 7;

        NeighbourFlags {
            use_flag: bits & NTF_USE != 0,
            self_flag: bits & NTF_SELF != 0,
            master: bits & NTF_MASTER != 0,
            proxy: bits & NTF_PROXY != 0,
            ext_learned: bits & NTF_EXT_LEARNED != 0,
            offloaded: bits & NTF_OFFLOADED != 0,
            sticky: bits & NTF_STICKY != 0,
            router: bits & NTF_ROUTER != 0,
        }
    }
}

impl NeighbourFlags {
    pub fn as_kernel_flag_names(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        if self.use_flag {
            flags.push("use");
        }
        if self.self_flag {
            flags.push("self");
        }
        if self.master {
            flags.push("master");
        }
        if self.proxy {
            flags.push("proxy");
        }
        if self.ext_learned {
            flags.push("extern_learn");
        }
        if self.offloaded {
            flags.push("offload");
        }
        if self.sticky {
            flags.push("sticky");
        }
        if self.router {
            flags.push("router");
        }
        flags
    }
}

/// Timing and reference statistics (`struct nda_cacheinfo`), defined in
/// [include/uapi/linux/neighbour.h](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/include/uapi/linux/neighbour.h).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NeighbourCacheInfo {
    pub confirmed: u32,
    pub used: u32,
    pub updated: u32,
    pub refcnt: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbour_state_to_u16() {
        let cases = [
            (NeighbourState::None, 0x00),
            (NeighbourState::Incomplete, 0x01),
            (NeighbourState::Reachable, 0x02),
            (NeighbourState::Stale, 0x04),
            (NeighbourState::Delay, 0x08),
            (NeighbourState::Probe, 0x10),
            (NeighbourState::Failed, 0x20),
            (NeighbourState::Noarp, 0x40),
            (NeighbourState::Permanent, 0x80),
            (NeighbourState::Other(0x03), 0x03),
            (NeighbourState::Other(0xFFFF), 0xFFFF),
        ];
        for (state, expected) in cases {
            assert_eq!(u16::from(state), expected);
        }
    }

    #[cfg(all(target_os = "linux", feature = "netlink"))]
    #[test]
    fn neighbour_state_round_trips_nud() {
        for raw in 0..=u16::MAX {
            let state = NeighbourState::from(Nud::from_bits_retain(raw));
            assert_eq!(u16::from(state), raw);
        }
    }

    #[test]
    fn neighbour_state_display_and_flag_names() {
        assert_eq!(NeighbourState::None.to_string(), "NONE");
        assert_eq!(NeighbourState::Reachable.to_string(), "REACHABLE");
        assert_eq!(NeighbourState::Permanent.to_string(), "PERMANENT");
        assert_eq!(NeighbourState::Other(0x123).to_string(), "0x123");

        assert!(NeighbourFlags::default().as_kernel_flag_names().is_empty());
        let all = NeighbourFlags {
            use_flag: true,
            self_flag: true,
            master: true,
            proxy: true,
            ext_learned: true,
            offloaded: true,
            sticky: true,
            router: true,
        };
        assert_eq!(
            all.as_kernel_flag_names(),
            vec![
                "use",
                "self",
                "master",
                "proxy",
                "extern_learn",
                "offload",
                "sticky",
                "router",
            ]
        );
    }
}
