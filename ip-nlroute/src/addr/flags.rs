/// Flags associated with an interface address.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressFlags {
    pub secondary: bool,
    pub nodad: bool,
    pub optimistic: bool,
    pub dadfailed: bool,
    pub homeaddress: bool,
    pub deprecated: bool,
    pub tentative: bool,
    pub permanent: bool,
}

#[cfg(all(target_os = "linux", feature = "netlink"))]
impl From<neli::consts::rtnl::IfaF> for AddressFlags {
    fn from(value: neli::consts::rtnl::IfaF) -> Self {
        use neli::consts::rtnl::IfaF;
        Self {
            secondary: value.contains(IfaF::SECONDARY),
            nodad: value.contains(IfaF::NODAD),
            optimistic: value.contains(IfaF::OPTIMISTIC),
            dadfailed: value.contains(IfaF::DADFAILED),
            homeaddress: value.contains(IfaF::HOMEADDRESS),
            deprecated: value.contains(IfaF::DEPRECATED),
            tentative: value.contains(IfaF::TENTATIVE),
            permanent: value.contains(IfaF::PERMANENT),
        }
    }
}

impl AddressFlags {
    pub fn as_kernel_flag_names(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        if self.secondary {
            flags.push("secondary");
        }
        if self.nodad {
            flags.push("nodad");
        }
        if self.optimistic {
            flags.push("optimistic");
        }
        if self.dadfailed {
            flags.push("dadfailed");
        }
        if self.homeaddress {
            flags.push("home");
        }
        if self.deprecated {
            flags.push("deprecated");
        }
        if self.tentative {
            flags.push("tentative");
        }
        if self.permanent {
            flags.push("permanent");
        }
        flags
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_flags_kernel_names() {
        assert!(AddressFlags::default().as_kernel_flag_names().is_empty());

        let all = AddressFlags {
            secondary: true,
            nodad: true,
            optimistic: true,
            dadfailed: true,
            homeaddress: true,
            deprecated: true,
            tentative: true,
            permanent: true,
        };
        assert_eq!(
            all.as_kernel_flag_names(),
            vec![
                "secondary",
                "nodad",
                "optimistic",
                "dadfailed",
                "home",
                "deprecated",
                "tentative",
                "permanent",
            ]
        );
    }
}
