#![allow(dead_code)]

use ip_nlroute::NetlinkRouteHandle;
use serde_json::Value;
use std::process::Command;

const NETNS_ENV: &str = "IP_NLROUTE_IN_NETNS";

/// Handle to commands and fixtures inside the test's isolated network namespace.
pub struct NetNs;

impl NetNs {
    pub fn open_handle(&self) -> NetlinkRouteHandle {
        NetlinkRouteHandle::open().expect("failed to open NetlinkRouteHandle")
    }

    pub fn ip(&self, args: &[&str]) -> String {
        run_cmd("ip", args)
    }

    pub fn ip_json(&self, args: &[&str]) -> Value {
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push("-j");
        full.extend_from_slice(args);
        let out = run_cmd("ip", &full);
        serde_json::from_str(&out).unwrap_or_else(|e| {
            panic!(
                "failed to parse `ip -j {}` JSON: {e}\noutput: {out}",
                args.join(" ")
            )
        })
    }

    pub fn bridge(&self, args: &[&str]) -> String {
        run_cmd("bridge", args)
    }

    pub fn bridge_json(&self, args: &[&str]) -> Value {
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push("-j");
        full.extend_from_slice(args);
        let out = run_cmd("bridge", &full);
        serde_json::from_str(&out).unwrap_or_else(|e| {
            panic!(
                "failed to parse `bridge -j {}` JSON: {e}\noutput: {out}",
                args.join(" ")
            )
        })
    }

    pub fn write_sysctl(&self, rel_path: &str, value: &str) {
        let path = format!("/proc/sys/{rel_path}");
        std::fs::write(&path, value)
            .unwrap_or_else(|e| panic!("failed to write {value:?} to {path}: {e}"));
    }

    pub fn add_dummy(&self, name: &str) {
        self.ip(&["link", "add", name, "type", "dummy"]);
    }

    pub fn add_dummy_up(&self, name: &str) {
        self.add_dummy(name);
        self.ip(&["link", "set", name, "up"]);
    }

    pub fn add_veth(&self, a: &str, b: &str) {
        self.ip(&["link", "add", a, "type", "veth", "peer", "name", b]);
    }
}

fn run_cmd(bin: &str, args: &[&str]) -> String {
    let output = Command::new(bin)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn `{bin} {}`: {e}", args.join(" ")));
    assert!(
        output.status.success(),
        "`{bin} {}` failed ({}):\nstdout: {}\nstderr: {}",
        args.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout)
        .unwrap_or_else(|e| panic!("non-UTF-8 stdout from `{bin} {}`: {e}", args.join(" ")))
}

/// Runs `f` inside a fresh, unprivileged user + network namespace (`unshare -Urn`).
///
/// Linux forbids `unshare(CLONE_NEWUSER)` in multi-threaded processes (including
/// Rust's default test runner and `neli::NlRouter`'s background thread), so the
/// outer test invocation re-execs itself inside `unshare -Urn` targeting only
/// `test_name`.
pub fn run_in_netns(test_name: &str, f: impl FnOnce(&NetNs)) {
    if std::env::var_os(NETNS_ENV).is_some() {
        f(&NetNs);
        return;
    }

    let exe = std::env::current_exe().expect("failed to locate test binary");
    let output = Command::new("unshare")
        .args(["-Urn", "--"])
        .arg(&exe)
        .args(["--exact", test_name, "--test-threads=1", "--nocapture"])
        .env(NETNS_ENV, "1")
        .output()
        .expect("failed to spawn `unshare -Urn` (is util-linux installed?)");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        output.status.success(),
        "netns test `{test_name}` failed ({}):\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        output.status,
    );
    assert!(
        stdout.contains("1 passed"),
        "netns child for `{test_name}` did not execute exactly 1 test:\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
    );
}

macro_rules! netns_test {
    ($name:ident, |$ns:ident| $body:block) => {
        #[test]
        fn $name() {
            common::run_in_netns(stringify!($name), |$ns| $body);
        }
    };
}
pub(crate) use netns_test;
