#![cfg(all(target_os = "linux", feature = "netlink"))]

mod common;

use common::netns_test;
use ip_nlroute::addr::delete::AddrDeleteRequest;
use ip_nlroute::addr::flush::AddrFlushRequest;
use ip_nlroute::addr::get::AddrGetRequest;
use ip_nlroute::error::Error;
use std::net::Ipv4Addr;

fn v4_addrs(ns: &common::NetNs, ifname: &str) -> Vec<(String, u64)> {
    let json = ns.ip_json(&["-4", "addr", "show", "dev", ifname]);
    let arr = json.as_array().expect("ip addr json array");
    if arr.is_empty() {
        return vec![];
    }
    arr[0]["addr_info"]
        .as_array()
        .expect("addr_info array")
        .iter()
        .map(|a| {
            (
                a["local"].as_str().expect("local").to_owned(),
                a["prefixlen"].as_u64().expect("prefixlen"),
            )
        })
        .collect()
}

netns_test!(addr_get_all_and_for_ifname, |ns| {
    ns.ip(&["link", "set", "lo", "up"]);
    ns.add_dummy_up("dummy0");
    ns.add_dummy_up("empty0");
    ns.ip(&[
        "addr",
        "add",
        "10.1.0.5/24",
        "broadcast",
        "10.1.0.255",
        "label",
        "dummy0:main",
        "dev",
        "dummy0",
    ]);
    ns.ip(&[
        "addr",
        "add",
        "10.2.0.1",
        "peer",
        "10.2.0.2/32",
        "dev",
        "dummy0",
    ]);

    let mut nl = ns.open_handle();

    let all = AddrGetRequest::all().send(&mut nl).unwrap();
    let names: Vec<_> = all
        .interfaces_iter()
        .filter_map(|i| i.if_name.as_deref())
        .collect();
    assert!(names.contains(&"lo"));
    assert!(names.contains(&"dummy0"));
    assert!(!names.contains(&"empty0"));

    let dummy = AddrGetRequest::for_ifname("dummy0")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    let iface = dummy.get_only().unwrap();
    assert_eq!(iface.if_name.as_deref(), Some("dummy0"));
    assert_eq!(iface.addresses_v4().len(), 2);

    let main = iface
        .addresses_v4()
        .iter()
        .find(|a| a.ip() == Some(Ipv4Addr::new(10, 1, 0, 5)))
        .expect("10.1.0.5 present");
    assert_eq!(main.prefix_len, 24);
    assert_eq!(main.peer_ip(), None);
    assert_eq!(main.broadcast, Some(Ipv4Addr::new(10, 1, 0, 255)));
    assert_eq!(main.label.as_deref(), Some("dummy0:main"));
    assert!(main.flags.permanent);
    assert!(!main.flags.secondary);

    let p2p = iface
        .addresses_v4()
        .iter()
        .find(|a| a.ip() == Some(Ipv4Addr::new(10, 2, 0, 1)))
        .expect("10.2.0.1 present");
    assert_eq!(p2p.prefix_len, 32);
    assert_eq!(p2p.peer_ip(), Some(Ipv4Addr::new(10, 2, 0, 2)));

    // An interface with no IPv4 addresses still yields a single entry for get_only().
    let empty = AddrGetRequest::for_ifname("empty0")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    let empty_iface = empty.get_only().unwrap();
    assert_eq!(empty_iface.if_name.as_deref(), Some("empty0"));
    assert!(empty_iface.addresses_v4().is_empty());

    assert!(matches!(
        AddrGetRequest::for_ifname("no_such_iface"),
        Err(Error::InterfaceLookup { .. })
    ));
});

netns_test!(addr_delete_normal_wrong_prefix_and_validation, |ns| {
    ns.add_dummy_up("dummy0");
    ns.ip(&["addr", "add", "10.0.0.1/24", "dev", "dummy0"]);
    ns.ip(&["addr", "add", "10.0.1.1/24", "dev", "dummy0"]);

    let mut nl = ns.open_handle();

    // Invalid prefix_len is rejected before hitting netlink.
    assert!(matches!(
        AddrDeleteRequest::for_ifname("dummy0", Ipv4Addr::new(10, 0, 0, 1), 33),
        Err(Error::InvalidPrefixLength {
            prefix_len: 33,
            max: 32
        })
    ));
    assert!(matches!(
        AddrDeleteRequest::for_index(2, Ipv4Addr::new(10, 0, 0, 1), 33).send(&mut nl),
        Err(Error::InvalidPrefixLength {
            prefix_len: 33,
            max: 32
        })
    ));

    // Wrong prefix length does not delete the address.
    assert!(
        AddrDeleteRequest::for_ifname("dummy0", Ipv4Addr::new(10, 0, 0, 1), 16)
            .unwrap()
            .send(&mut nl)
            .is_err()
    );
    assert_eq!(v4_addrs(ns, "dummy0").len(), 2);

    // Exact match deletes only the targeted address.
    AddrDeleteRequest::for_ifname("dummy0", Ipv4Addr::new(10, 0, 0, 1), 24)
        .unwrap()
        .send(&mut nl)
        .unwrap();
    assert_eq!(v4_addrs(ns, "dummy0"), vec![("10.0.1.1".into(), 24)]);

    // Deleting the same address a second time fails.
    assert!(
        AddrDeleteRequest::for_ifname("dummy0", Ipv4Addr::new(10, 0, 0, 1), 24)
            .unwrap()
            .send(&mut nl)
            .is_err()
    );
});

netns_test!(addr_delete_peer_and_scope_host, |ns| {
    ns.ip(&["link", "set", "lo", "up"]);
    ns.add_dummy_up("dummy0");
    ns.ip(&[
        "addr",
        "add",
        "10.0.0.1",
        "peer",
        "10.0.0.2/24",
        "dev",
        "dummy0",
    ]);
    ns.ip(&[
        "addr",
        "add",
        "10.0.1.1",
        "peer",
        "10.0.1.2/32",
        "dev",
        "dummy0",
    ]);
    ns.ip(&[
        "addr",
        "add",
        "10.0.2.1",
        "peer",
        "10.0.99.2/24",
        "dev",
        "dummy0",
    ]);

    let mut nl = ns.open_handle();

    // Peer in the same subnet matches and is deleted.
    AddrDeleteRequest::for_ifname("dummy0", Ipv4Addr::new(10, 0, 0, 1), 24)
        .unwrap()
        .send(&mut nl)
        .unwrap();

    // Peer outside local/prefix_len (/32 or different /24) does not match.
    assert!(
        AddrDeleteRequest::for_ifname("dummy0", Ipv4Addr::new(10, 0, 1, 1), 32)
            .unwrap()
            .send(&mut nl)
            .is_err()
    );
    assert!(
        AddrDeleteRequest::for_ifname("dummy0", Ipv4Addr::new(10, 0, 2, 1), 24)
            .unwrap()
            .send(&mut nl)
            .is_err()
    );
    assert_eq!(
        v4_addrs(ns, "dummy0"),
        vec![("10.0.1.1".into(), 32), ("10.0.2.1".into(), 24)]
    );

    // Scope is ignored by inet_rtm_deladdr, so scope-host addresses can be removed.
    AddrDeleteRequest::for_ifname("lo", Ipv4Addr::new(127, 0, 0, 1), 8)
        .unwrap()
        .send(&mut nl)
        .unwrap();
    assert!(v4_addrs(ns, "lo").is_empty());
});

netns_test!(addr_flush_promote_secondaries_disabled_and_enabled, |ns| {
    ns.add_dummy_up("dummy0");

    // Disable promote_secondaries and add primary + secondary across two subnets,
    // plus an IPv6 address that flush must leave untouched.
    ns.write_sysctl("net/ipv4/conf/dummy0/promote_secondaries", "0");
    ns.ip(&["addr", "add", "10.1.0.1/24", "dev", "dummy0"]);
    ns.ip(&["addr", "add", "10.1.0.2/24", "dev", "dummy0"]);
    ns.ip(&["addr", "add", "10.2.0.1/24", "dev", "dummy0"]);
    ns.ip(&["addr", "add", "10.2.0.2/24", "dev", "dummy0"]);
    ns.ip(&["-6", "addr", "add", "fd00::1/64", "dev", "dummy0"]);

    let mut nl = ns.open_handle();

    let res = AddrFlushRequest::for_ifname("dummy0")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    assert_eq!(res.addresses_flushed, 4);
    assert!(v4_addrs(ns, "dummy0").is_empty());

    // IPv6 address was not flushed.
    let v6 = ns.ip_json(&["-6", "addr", "show", "dev", "dummy0"]);
    let has_fd00 = v6[0]["addr_info"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["local"].as_str() == Some("fd00::1"));
    assert!(has_fd00, "IPv6 address should remain untouched");

    // Flushing an already-empty interface succeeds with 0.
    let res = AddrFlushRequest::for_ifname("dummy0")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    assert_eq!(res.addresses_flushed, 0);

    // Repeat with promote_secondaries=1.
    ns.write_sysctl("net/ipv4/conf/dummy0/promote_secondaries", "1");
    ns.ip(&["addr", "add", "10.3.0.1/24", "dev", "dummy0"]);
    ns.ip(&["addr", "add", "10.3.0.2/24", "dev", "dummy0"]);
    let res = AddrFlushRequest::for_ifname("dummy0")
        .unwrap()
        .send(&mut nl)
        .unwrap();
    assert_eq!(res.addresses_flushed, 2);
    assert!(v4_addrs(ns, "dummy0").is_empty());
});
