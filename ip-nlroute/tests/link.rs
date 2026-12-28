#![cfg(all(target_os = "linux", feature = "netlink"))]

mod common;

use common::netns_test;
use ip_nlroute::error::Error;
use ip_nlroute::link::{LinkDeleteRequest, LinkGetRequest, LinkSetRequest, LinkType};
use macaddr::MacAddr6;

netns_test!(link_get_all_and_for_ifname, |ns| {
    ns.add_dummy_up("dummy0");
    ns.ip(&["link", "add", "br0", "type", "bridge"]);
    ns.ip(&["link", "set", "dummy0", "master", "br0"]);

    let mut nl = ns.open_handle();

    let all = LinkGetRequest::all().send(&mut nl).unwrap();
    let names: Vec<_> = all
        .links_iter()
        .filter_map(|l| l.if_name.as_deref())
        .collect();
    assert!(names.contains(&"lo"));
    assert!(names.contains(&"dummy0"));
    assert!(names.contains(&"br0"));

    let lo_resp = LinkGetRequest::for_ifname("lo")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    let lo = lo_resp.get_only().unwrap();
    assert_eq!(lo.hw_type, LinkType::Loopback);
    assert!(lo.flags.loopback);
    assert_eq!(lo.kind, None);

    let dummy_resp = LinkGetRequest::for_ifname("dummy0")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    let dummy = dummy_resp.get_only().unwrap();
    assert_eq!(dummy.hw_type, LinkType::Ether);
    assert!(dummy.flags.up);
    assert!(dummy.flags.noarp);
    assert_eq!(dummy.kind.as_deref(), Some("dummy"));
    assert_eq!(dummy.master_name.as_deref(), Some("br0"));
    assert!(dummy.master.is_some());

    assert!(matches!(
        LinkGetRequest::for_ifname("no_such_link"),
        Err(Error::InterfaceLookup { .. })
    ));
});

netns_test!(link_set_and_delete, |ns| {
    ns.add_dummy("dummy0");
    ns.ip(&["link", "add", "br0", "type", "bridge"]);

    let mut nl = ns.open_handle();

    let mac = MacAddr6::new(0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0xee);
    let set_resp = LinkSetRequest::for_ifname("dummy0")
        .unwrap()
        .master_ifname("br0")
        .unwrap()
        .promisc(true)
        .mtu(1400)
        .address(mac)
        .up(true)
        .send(&mut nl)
        .unwrap();

    let info = &ns.ip_json(&["-d", "link", "show", "dummy0"])[0];
    assert_eq!(info["ifindex"].as_u64(), Some(set_resp.if_index as u64));
    assert_eq!(info["mtu"].as_u64(), Some(1400));
    assert_eq!(info["address"].as_str(), Some("02:aa:bb:cc:dd:ee"));
    assert_eq!(info["master"].as_str(), Some("br0"));
    let flags: Vec<_> = info["flags"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(flags.contains(&"UP"));
    assert!(flags.contains(&"PROMISC"));

    // Detach from master and bring down.
    LinkSetRequest::for_ifname("dummy0")
        .unwrap()
        .nomaster()
        .promisc(false)
        .up(false)
        .send(&mut nl)
        .unwrap();

    let info = &ns.ip_json(&["-d", "link", "show", "dummy0"])[0];
    assert!(info.get("master").is_none());
    let flags: Vec<_> = info["flags"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(!flags.contains(&"UP"));
    assert!(!flags.contains(&"PROMISC"));

    // Delete link and verify it is gone.
    let del_resp = LinkDeleteRequest::for_ifname("dummy0")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    assert_eq!(del_resp.if_index, set_resp.if_index);

    let all = ns.ip_json(&["link", "show"]);
    assert!(
        !all.as_array()
            .unwrap()
            .iter()
            .any(|l| l["ifname"].as_str() == Some("dummy0"))
    );
    assert!(matches!(
        LinkDeleteRequest::for_ifname("dummy0"),
        Err(Error::InterfaceLookup { .. })
    ));
});
