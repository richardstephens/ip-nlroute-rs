#![cfg(target_os = "linux")]

use serde_json::Value;
use std::process::{Command, Output};

const NETNS_ENV: &str = "IP_NLROUTE_CLI_IN_NETNS";

fn run_in_netns(test_name: &str, f: impl FnOnce()) {
    if std::env::var_os(NETNS_ENV).is_some() {
        f();
        return;
    }

    let exe = std::env::current_exe().expect("failed to locate test binary");
    let output = Command::new("unshare")
        .args(["-Urn", "--"])
        .arg(&exe)
        .args(["--exact", test_name, "--test-threads=1", "--nocapture"])
        .env(NETNS_ENV, "1")
        .output()
        .expect("failed to spawn `unshare -Urn`");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "cli netns test `{test_name}` failed ({}):\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        output.status,
    );
    assert!(
        stdout.contains("1 passed"),
        "cli netns child for `{test_name}` did not run 1 test:\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
    );
}

fn ip(args: &[&str]) -> String {
    let out = Command::new("ip").args(args).output().expect("spawn ip");
    assert!(
        out.status.success(),
        "`ip {}` failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn ip_json(args: &[&str]) -> Value {
    let mut full = vec!["-j"];
    full.extend_from_slice(args);
    serde_json::from_str(&ip(&full)).unwrap()
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ip-nlroute-cli"))
        .args(args)
        .output()
        .expect("spawn ip-nlroute-cli")
}

#[test]
fn cli_addr_show_del_and_flush() {
    run_in_netns("cli_addr_show_del_and_flush", || {
        ip(&["link", "add", "dummy0", "type", "dummy"]);
        ip(&["link", "set", "dummy0", "up"]);
        std::fs::write("/proc/sys/net/ipv4/conf/dummy0/promote_secondaries", "0").unwrap();
        ip(&["addr", "add", "10.0.0.1/24", "dev", "dummy0"]);
        ip(&["addr", "add", "10.0.0.2/24", "dev", "dummy0"]);
        ip(&["addr", "add", "10.1.0.1/24", "dev", "dummy0"]);

        let show = cli(&["addr", "show", "--ifname", "dummy0"]);
        assert!(show.status.success());
        let stdout = String::from_utf8_lossy(&show.stdout);
        assert!(stdout.contains("10.0.0.1"));
        assert!(stdout.contains("10.1.0.1"));

        // Invalid prefix_len is rejected at argument parsing.
        let bad = cli(&[
            "addr",
            "del",
            "--ifname",
            "dummy0",
            "--ip",
            "10.1.0.1",
            "--prefix-len",
            "33",
        ]);
        assert!(!bad.status.success());

        // Delete one address cleanly.
        let del = cli(&[
            "addr",
            "del",
            "--ifname",
            "dummy0",
            "--ip",
            "10.1.0.1",
            "--prefix-len",
            "24",
        ]);
        assert!(
            del.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&del.stderr)
        );

        // Flush remaining primary + secondary with promote_secondaries=0.
        let flush = cli(&["addr", "flush", "--ifname", "dummy0"]);
        assert!(
            flush.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&flush.stderr)
        );
        let after = ip_json(&["-4", "addr", "show", "dev", "dummy0"]);
        let addrs: Vec<_> = after
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|iface| iface["addr_info"].as_array().into_iter().flatten())
            .collect();
        assert!(addrs.is_empty());
    });
}

#[test]
fn cli_route_show_and_del_default() {
    run_in_netns("cli_route_show_and_del_default", || {
        ip(&["link", "add", "dummy0", "type", "dummy"]);
        ip(&["link", "set", "dummy0", "up"]);
        ip(&["addr", "add", "10.10.0.1/24", "dev", "dummy0"]);
        ip(&[
            "route",
            "add",
            "default",
            "via",
            "10.10.0.2",
            "dev",
            "dummy0",
        ]);
        ip(&[
            "route",
            "add",
            "default",
            "via",
            "10.10.0.3",
            "dev",
            "dummy0",
            "metric",
            "100",
        ]);
        ip(&[
            "route",
            "add",
            "default",
            "via",
            "10.10.0.4",
            "dev",
            "dummy0",
            "metric",
            "200",
        ]);

        let show = cli(&["route", "show"]);
        assert!(show.status.success());
        let stdout = String::from_utf8_lossy(&show.stdout);
        assert!(stdout.contains("10.10.0.2"));
        assert!(stdout.contains("10.10.0.3"));

        // Nonexistent interface must fail rather than silently succeeding.
        let bad = cli(&["route", "del-default", "--ifname", "no_such_dev"]);
        assert!(!bad.status.success());

        // --metric 0 deletes only the metric-0 default route (where RTA_PRIORITY is absent).
        let del0 = cli(&[
            "route",
            "del-default",
            "--ifname",
            "dummy0",
            "--metric",
            "0",
        ]);
        assert!(
            del0.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&del0.stderr)
        );

        // --gateway filters to a single remaining default route.
        let del_gw = cli(&[
            "route",
            "del-default",
            "--ifname",
            "dummy0",
            "--gateway",
            "10.10.0.4",
        ]);
        assert!(
            del_gw.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&del_gw.stderr)
        );

        let remaining = ip_json(&["-4", "route", "show", "default"]);
        let routes = remaining.as_array().unwrap();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0]["gateway"].as_str(), Some("10.10.0.3"));
        assert_eq!(routes[0]["metric"].as_u64(), Some(100));
    });
}

#[test]
fn cli_link_show() {
    run_in_netns("cli_link_show", || {
        ip(&["link", "add", "dummy0", "type", "dummy"]);

        let show = cli(&["link", "show", "--ifname", "dummy0"]);
        assert!(show.status.success());
        let stdout = String::from_utf8_lossy(&show.stdout);
        assert!(stdout.contains("dummy0"));

        let bad = cli(&["link", "show", "--ifname", "no_such_link"]);
        assert!(!bad.status.success());
    });
}
