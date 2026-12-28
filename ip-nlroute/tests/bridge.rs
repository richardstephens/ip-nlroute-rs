#![cfg(all(target_os = "linux", feature = "netlink"))]

mod common;

use common::netns_test;
use ip_nlroute::link::{
    BridgeCreateRequest, BridgeOptions, BridgeSetRequest, BridgeVlanAddRequest,
    BridgeVlanDelRequest, LinkSetRequest,
};
use macaddr::MacAddr6;
use serde_json::Value;

fn vlans_for(json: &Value, ifname: &str) -> Vec<(u64, Vec<String>)> {
    json.as_array()
        .expect("bridge vlan json array")
        .iter()
        .find(|entry| entry["ifname"].as_str() == Some(ifname))
        .map(|entry| {
            entry["vlans"]
                .as_array()
                .expect("vlans array")
                .iter()
                .map(|v| {
                    let vid = v["vlan"].as_u64().expect("vlan id");
                    let flags = v
                        .get("flags")
                        .and_then(|f| f.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|s| s.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    (vid, flags)
                })
                .collect()
        })
        .unwrap_or_default()
}

netns_test!(bridge_create_and_set_options, |ns| {
    ns.add_dummy("dummy0");
    let mut nl = ns.open_handle();

    let opts = BridgeOptions::new()
        .stp(true)
        .forward_delay(400)
        .hello_time(200)
        .max_age(2000)
        .ageing_time(30000)
        .priority(4096)
        .vlan_filtering(true);
    let mac = MacAddr6::new(0x02, 0x11, 0x22, 0x33, 0x44, 0x55);

    let created = BridgeCreateRequest::new("br0")
        .options(opts)
        .address(mac)
        .send(&mut nl)
        .unwrap();
    assert_eq!(created.name, "br0");

    // Creating a duplicate bridge name must fail (NLM_F_EXCL).
    assert!(BridgeCreateRequest::new("br0").send(&mut nl).is_err());

    let br = &ns.ip_json(&["-d", "link", "show", "br0"])[0];
    assert_eq!(br["address"].as_str(), Some("02:11:22:33:44:55"));
    assert_eq!(br["linkinfo"]["info_kind"].as_str(), Some("bridge"));
    let data = &br["linkinfo"]["info_data"];
    assert_eq!(data["stp_state"].as_u64(), Some(1));
    assert_eq!(data["forward_delay"].as_u64(), Some(400));
    assert_eq!(data["hello_time"].as_u64(), Some(200));
    assert_eq!(data["max_age"].as_u64(), Some(2000));
    assert_eq!(data["ageing_time"].as_u64(), Some(30000));
    assert_eq!(data["priority"].as_u64(), Some(4096));
    assert_eq!(data["vlan_filtering"].as_u64(), Some(1));

    // Update options via BridgeSetRequest.
    BridgeSetRequest::for_ifname("br0")
        .unwrap()
        .options(BridgeOptions::new().stp(false).priority(8192))
        .send(&mut nl)
        .unwrap();

    let br = &ns.ip_json(&["-d", "link", "show", "br0"])[0];
    let data = &br["linkinfo"]["info_data"];
    assert_eq!(data["stp_state"].as_u64(), Some(0));
    assert_eq!(data["priority"].as_u64(), Some(8192));

    // Applying bridge options to a non-bridge fails.
    assert!(
        BridgeSetRequest::for_ifname("dummy0")
            .unwrap()
            .options(BridgeOptions::new().stp(true))
            .send(&mut nl)
            .is_err()
    );
});

netns_test!(bridge_vlan_add_and_del_port_and_self, |ns| {
    ns.add_dummy("dummy0");
    let mut nl = ns.open_handle();

    BridgeCreateRequest::new("br0")
        .options(BridgeOptions::new().vlan_filtering(true))
        .send(&mut nl)
        .unwrap();
    LinkSetRequest::for_ifname("dummy0")
        .unwrap()
        .master_ifname("br0")
        .unwrap()
        .up(true)
        .send(&mut nl)
        .unwrap();
    LinkSetRequest::for_ifname("br0")
        .unwrap()
        .up(true)
        .send(&mut nl)
        .unwrap();

    // Add VLAN 10 as PVID + untagged on member port, and VLAN 20 tagged on port.
    BridgeVlanAddRequest::for_ifname("dummy0", 10)
        .unwrap()
        .pvid(true)
        .untagged(true)
        .send(&mut nl)
        .unwrap();
    BridgeVlanAddRequest::for_ifname("dummy0", 20)
        .unwrap()
        .send(&mut nl)
        .unwrap();

    // Add VLAN 30 on the bridge itself (self_link = true).
    BridgeVlanAddRequest::for_ifname("br0", 30)
        .unwrap()
        .self_link(true)
        .pvid(true)
        .untagged(true)
        .send(&mut nl)
        .unwrap();

    // Omitting self_link on the bridge itself fails.
    assert!(
        BridgeVlanAddRequest::for_ifname("br0", 31)
            .unwrap()
            .send(&mut nl)
            .is_err()
    );

    // Invalid VID 0 fails.
    assert!(
        BridgeVlanAddRequest::for_ifname("dummy0", 0)
            .unwrap()
            .send(&mut nl)
            .is_err()
    );

    let after_add = ns.bridge_json(&["vlan", "show"]);
    let port_vlans = vlans_for(&after_add, "dummy0");
    assert!(port_vlans.iter().any(|(vid, flags)| *vid == 10
        && flags.iter().any(|f| f == "PVID")
        && flags.iter().any(|f| f == "Egress Untagged")));
    assert!(
        port_vlans
            .iter()
            .any(|(vid, flags)| *vid == 20 && flags.is_empty())
    );
    let br_vlans = vlans_for(&after_add, "br0");
    assert!(br_vlans.iter().any(|(vid, flags)| *vid == 30
        && flags.iter().any(|f| f == "PVID")
        && flags.iter().any(|f| f == "Egress Untagged")));

    // Remove the VLANs and verify they are gone.
    BridgeVlanDelRequest::for_ifname("dummy0", 10)
        .unwrap()
        .send(&mut nl)
        .unwrap();
    BridgeVlanDelRequest::for_ifname("dummy0", 20)
        .unwrap()
        .send(&mut nl)
        .unwrap();
    BridgeVlanDelRequest::for_ifname("br0", 30)
        .unwrap()
        .self_link(true)
        .send(&mut nl)
        .unwrap();

    let after_del = ns.bridge_json(&["vlan", "show"]);
    assert!(
        !vlans_for(&after_del, "dummy0")
            .iter()
            .any(|(v, _)| *v == 10 || *v == 20)
    );
    assert!(!vlans_for(&after_del, "br0").iter().any(|(v, _)| *v == 30));
});
