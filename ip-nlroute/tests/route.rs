#![cfg(all(target_os = "linux", feature = "netlink"))]

mod common;

use common::netns_test;
use ip_nlroute::route::delete::RouteDeleteRequest;
use ip_nlroute::route::get::RouteGetRequest;
use ip_nlroute::route::{RouteProtocol, RouteScope, RouteType};
use std::net::Ipv4Addr;

netns_test!(route_get_fields_and_to_match, |ns| {
    ns.add_dummy_up("dummy0");
    ns.ip(&["addr", "add", "10.10.0.1/24", "dev", "dummy0"]);
    ns.add_veth("veth0", "veth1");
    ns.ip(&["link", "set", "veth0", "up"]);
    ns.ip(&["addr", "add", "10.30.0.1/24", "dev", "veth0"]);

    ns.ip(&[
        "route",
        "add",
        "default",
        "via",
        "10.10.0.2",
        "dev",
        "dummy0",
        "metric",
        "100",
    ]);
    ns.ip(&[
        "route",
        "add",
        "10.77.0.0/24",
        "via",
        "10.10.0.99",
        "dev",
        "dummy0",
        "onlink",
    ]);
    ns.ip(&["route", "add", "blackhole", "10.97.0.0/24"]);

    let mut nl = ns.open_handle();
    let all = RouteGetRequest::new().send(&mut nl).unwrap();

    let def = all
        .routes
        .iter()
        .find(|r| r.dst_prefix_len == 0)
        .expect("default route");
    assert_eq!(def.dst, None);
    assert_eq!(def.gateway, Some(Ipv4Addr::new(10, 10, 0, 2)));
    assert_eq!(def.oif_name.as_deref(), Some("dummy0"));
    assert!(def.oif.is_some());
    assert_eq!(def.metric, Some(100));
    assert_eq!(def.protocol, RouteProtocol::Boot);
    assert_eq!(def.scope, RouteScope::Universe);
    assert_eq!(def.route_type, RouteType::Unicast);

    let onlink = all
        .routes
        .iter()
        .find(|r| r.dst == Some(Ipv4Addr::new(10, 77, 0, 0)))
        .expect("onlink route");
    assert!(onlink.flags.onlink);

    // veth1 is still DOWN so veth0's connected route has linkdown set.
    let linkdown = all
        .routes
        .iter()
        .find(|r| r.dst == Some(Ipv4Addr::new(10, 30, 0, 0)))
        .expect("veth0 route");
    assert!(linkdown.flags.linkdown);
    assert_eq!(linkdown.protocol, RouteProtocol::Kernel);
    assert_eq!(linkdown.scope, RouteScope::Link);
    assert_eq!(linkdown.prefsrc, Some(Ipv4Addr::new(10, 30, 0, 1)));

    let bh = all
        .routes
        .iter()
        .find(|r| r.dst == Some(Ipv4Addr::new(10, 97, 0, 0)))
        .expect("blackhole route");
    assert_eq!(bh.route_type, RouteType::Blackhole);
    assert_eq!(bh.oif, None);
    assert_eq!(bh.oif_name, None);

    // to_match keeps only covering routes (10.10.0.0/24 and default).
    let matched = RouteGetRequest::new()
        .to_match(Ipv4Addr::new(10, 10, 0, 42))
        .send(&mut nl)
        .unwrap();
    let dsts: Vec<_> = matched
        .routes
        .iter()
        .map(|r| (r.dst, r.dst_prefix_len))
        .collect();
    assert!(dsts.contains(&(None, 0)));
    assert!(dsts.contains(&(Some(Ipv4Addr::new(10, 10, 0, 0)), 24)));
    assert!(!dsts.contains(&(Some(Ipv4Addr::new(10, 30, 0, 0)), 24)));
    assert!(!dsts.contains(&(Some(Ipv4Addr::new(10, 77, 0, 0)), 24)));
});

netns_test!(route_delete_preserves_tos_and_siblings, |ns| {
    ns.add_dummy_up("dummy0");
    ns.ip(&["addr", "add", "10.10.0.1/24", "dev", "dummy0"]);
    ns.ip(&[
        "route",
        "add",
        "10.99.0.0/24",
        "via",
        "10.10.0.2",
        "dev",
        "dummy0",
    ]);
    ns.ip(&[
        "route",
        "add",
        "10.99.0.0/24",
        "tos",
        "0x10",
        "via",
        "10.10.0.2",
        "dev",
        "dummy0",
    ]);

    let mut nl = ns.open_handle();
    let routes = RouteGetRequest::new().send(&mut nl).unwrap().routes;

    let tos_route = routes
        .iter()
        .find(|r| r.dst == Some(Ipv4Addr::new(10, 99, 0, 0)) && r.tos == 0x10)
        .expect("tos 0x10 route");

    RouteDeleteRequest::for_route(tos_route)
        .unwrap()
        .send(&mut nl)
        .unwrap();

    // Deleting the same tos route again fails.
    assert!(
        RouteDeleteRequest::for_route(tos_route)
            .unwrap()
            .send(&mut nl)
            .is_err()
    );

    // The tos 0 sibling must still be intact.
    let remaining: Vec<_> = RouteGetRequest::new()
        .send(&mut nl)
        .unwrap()
        .routes
        .into_iter()
        .filter(|r| r.dst == Some(Ipv4Addr::new(10, 99, 0, 0)))
        .collect();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].tos, 0);
});

netns_test!(route_delete_ecmp_nhid_metrics_and_onlink, |ns| {
    ns.add_dummy_up("dummy1");
    ns.ip(&["addr", "add", "10.10.0.1/24", "dev", "dummy1"]);
    ns.add_dummy_up("dummy2");
    ns.ip(&["addr", "add", "10.20.0.1/24", "dev", "dummy2"]);
    ns.add_veth("veth0", "veth1");
    ns.ip(&["link", "set", "veth0", "up"]);
    ns.ip(&["addr", "add", "10.30.0.1/24", "dev", "veth0"]);

    // Single-hop + ECMP (with a linkdown nexthop) at the same metric.
    ns.ip(&[
        "route",
        "add",
        "10.88.0.0/24",
        "via",
        "10.20.0.2",
        "dev",
        "dummy2",
        "metric",
        "100",
    ]);
    ns.ip(&[
        "route",
        "append",
        "10.88.0.0/24",
        "metric",
        "100",
        "nexthop",
        "via",
        "10.10.0.2",
        "dev",
        "dummy1",
        "nexthop",
        "via",
        "10.30.0.2",
        "dev",
        "veth0",
    ]);

    // Nexthop-object route (RTA_NH_ID).
    ns.ip(&[
        "nexthop",
        "add",
        "id",
        "42",
        "via",
        "10.10.0.2",
        "dev",
        "dummy1",
    ]);
    ns.ip(&["route", "add", "10.80.0.0/24", "nhid", "42"]);

    // Route with RTA_METRICS (mtu).
    ns.ip(&[
        "route",
        "add",
        "10.81.0.0/24",
        "via",
        "10.10.0.2",
        "dev",
        "dummy1",
        "mtu",
        "1200",
    ]);

    // Onlink route.
    ns.ip(&[
        "route",
        "add",
        "10.82.0.0/24",
        "via",
        "10.10.0.99",
        "dev",
        "dummy1",
        "onlink",
    ]);

    let mut nl = ns.open_handle();
    let routes = RouteGetRequest::new().send(&mut nl).unwrap().routes;

    // Delete ECMP route and verify the single-hop sibling survived.
    let ecmp = routes
        .iter()
        .find(|r| r.dst == Some(Ipv4Addr::new(10, 88, 0, 0)) && r.oif.is_none())
        .expect("ecmp route");
    RouteDeleteRequest::for_route(ecmp)
        .unwrap()
        .send(&mut nl)
        .unwrap();

    // Delete nhid, mtu, and onlink routes.
    for target in [
        Ipv4Addr::new(10, 80, 0, 0),
        Ipv4Addr::new(10, 81, 0, 0),
        Ipv4Addr::new(10, 82, 0, 0),
    ] {
        let r = routes
            .iter()
            .find(|r| r.dst == Some(target))
            .unwrap_or_else(|| panic!("route {target} missing"));
        RouteDeleteRequest::for_route(r)
            .unwrap()
            .send(&mut nl)
            .unwrap();
    }

    let after = RouteGetRequest::new().send(&mut nl).unwrap().routes;
    let rem_88: Vec<_> = after
        .iter()
        .filter(|r| r.dst == Some(Ipv4Addr::new(10, 88, 0, 0)))
        .collect();
    assert_eq!(rem_88.len(), 1);
    assert_eq!(rem_88[0].oif_name.as_deref(), Some("dummy2"));

    for gone in [
        Ipv4Addr::new(10, 80, 0, 0),
        Ipv4Addr::new(10, 81, 0, 0),
        Ipv4Addr::new(10, 82, 0, 0),
    ] {
        assert!(!after.iter().any(|r| r.dst == Some(gone)));
    }
});
