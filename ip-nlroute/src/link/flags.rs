/// Flags associated with a network link (`IFF_*`).
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkFlags {
    pub up: bool,
    pub broadcast: bool,
    pub loopback: bool,
    pub pointopoint: bool,
    pub running: bool,
    pub noarp: bool,
    pub promisc: bool,
    pub allmulti: bool,
    pub master: bool,
    pub slave: bool,
    pub multicast: bool,
    pub lower_up: bool,
    pub dormant: bool,
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<neli::consts::rtnl::Iff> for LinkFlags {
    fn from(value: neli::consts::rtnl::Iff) -> Self {
        use neli::consts::rtnl::Iff;
        Self {
            up: value.contains(Iff::UP),
            broadcast: value.contains(Iff::BROADCAST),
            loopback: value.contains(Iff::LOOPBACK),
            pointopoint: value.contains(Iff::POINTOPOINT),
            running: value.contains(Iff::RUNNING),
            noarp: value.contains(Iff::NOARP),
            promisc: value.contains(Iff::PROMISC),
            allmulti: value.contains(Iff::ALLMULTI),
            master: value.contains(Iff::MASTER),
            slave: value.contains(Iff::SLAVE),
            multicast: value.contains(Iff::MULTICAST),
            lower_up: value.contains(Iff::LOWERUP),
            dormant: value.contains(Iff::DORMANT),
        }
    }
}

impl LinkFlags {
    pub fn as_kernel_flag_names(&self) -> Vec<&'static str> {
        let mut flags = vec![];
        if self.loopback {
            flags.push("LOOPBACK");
        }
        if self.broadcast {
            flags.push("BROADCAST");
        }
        if self.pointopoint {
            flags.push("POINTOPOINT");
        }
        if self.multicast {
            flags.push("MULTICAST");
        }
        if self.noarp {
            flags.push("NOARP");
        }
        if self.allmulti {
            flags.push("ALLMULTI");
        }
        if self.promisc {
            flags.push("PROMISC");
        }
        if self.master {
            flags.push("MASTER");
        }
        if self.slave {
            flags.push("SLAVE");
        }
        if self.running {
            flags.push("RUNNING");
        }
        if self.up {
            flags.push("UP");
        }
        if self.lower_up {
            flags.push("LOWER_UP");
        }
        if self.dormant {
            flags.push("DORMANT");
        }

        flags
    }
}
