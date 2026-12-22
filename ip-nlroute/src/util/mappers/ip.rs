use crate::error::Error;
use neli::{attr::Attribute, consts::rtnl::RtaType, rtnl::Rtattr, types::Buffer};
use std::net::Ipv4Addr;

pub fn rtattr_to_ipv4<T: RtaType>(rtattr: &Rtattr<T, Buffer>) -> Result<Ipv4Addr, Error> {
    let ip = Ipv4Addr::from(u32::from_be(rtattr.get_payload_as::<u32>().map_err(
        |e| Error::Deserialise {
            what: "IPv4 address",
            source: Box::new(e),
        },
    )?));
    Ok(ip)
}

pub fn rtattr_to_string<T: RtaType>(rtattr: &Rtattr<T, Buffer>) -> Result<String, Error> {
    rtattr
        .get_payload_as_with_len::<String>()
        .map_err(|e| Error::Deserialise {
            what: "string attribute",
            source: Box::new(e),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neli::consts::rtnl::Ifla;
    use neli::rtnl::RtattrBuilder;

    fn make_attr(payload: &[u8]) -> Rtattr<Ifla, Buffer> {
        RtattrBuilder::default()
            .rta_type(Ifla::Ifname)
            .rta_payload(payload)
            .build()
            .unwrap()
    }

    #[test]
    fn rtattr_to_ipv4_parses_valid_addresses() {
        let cases = [
            ([0, 0, 0, 0], Ipv4Addr::UNSPECIFIED),
            ([10, 0, 0, 1], Ipv4Addr::new(10, 0, 0, 1)),
            ([127, 0, 0, 1], Ipv4Addr::LOCALHOST),
            ([192, 168, 1, 254], Ipv4Addr::new(192, 168, 1, 254)),
            ([255, 255, 255, 255], Ipv4Addr::BROADCAST),
        ];
        for (bytes, expected) in cases {
            assert_eq!(rtattr_to_ipv4(&make_attr(&bytes)).unwrap(), expected);
        }
    }

    #[test]
    fn rtattr_to_ipv4_rejects_short_payloads() {
        assert!(matches!(
            rtattr_to_ipv4(&make_attr(&[])),
            Err(Error::Deserialise { .. })
        ));
        assert!(matches!(
            rtattr_to_ipv4(&make_attr(&[10, 0, 0])),
            Err(Error::Deserialise { .. })
        ));
    }

    #[test]
    fn rtattr_to_string_parses_nul_terminated_strings() {
        assert_eq!(rtattr_to_string(&make_attr(b"eth0\0")).unwrap(), "eth0");
        assert_eq!(
            rtattr_to_string(&make_attr(b"dummy0:lbl\0")).unwrap(),
            "dummy0:lbl"
        );
        assert_eq!(rtattr_to_string(&make_attr(b"\0")).unwrap(), "");
    }

    #[test]
    fn rtattr_to_string_rejects_invalid_utf8() {
        assert!(matches!(
            rtattr_to_string(&make_attr(b"\xff\xfe\0")),
            Err(Error::Deserialise { .. })
        ));
    }
}
