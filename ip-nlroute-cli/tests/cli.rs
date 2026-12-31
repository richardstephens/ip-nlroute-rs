#![cfg(target_os = "linux")]

use serde_json::Value;
use std::ffi::CStr;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const NETNS_ENV: &str = "IP_NLROUTE_CLI_IN_NETNS";
const FALLBACK_BIN_DIRS: &[&str] = &["/usr/sbin", "/sbin", "/usr/bin", "/bin"];

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

fn resolve_bin(name: &str, env_var: &str) -> PathBuf {
    if let Some(override_path) = std::env::var_os(env_var)
        && !override_path.is_empty()
    {
        return PathBuf::from(override_path);
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if is_executable(&candidate) {
                return candidate;
            }
        }
    }

    for dir in FALLBACK_BIN_DIRS {
        let candidate = Path::new(dir).join(name);
        if is_executable(&candidate) {
            return candidate;
        }
    }

    panic!(
        "could not find `{name}` in PATH or standard directories ({}); install iproute2 or set {env_var}",
        FALLBACK_BIN_DIRS.join(", ")
    );
}

fn write_proc_file(path: &CStr, content: &[u8]) -> io::Result<()> {
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_WRONLY) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let written = unsafe { libc::write(fd, content.as_ptr().cast(), content.len()) };
    let write_err = if written < 0 {
        Some(io::Error::last_os_error())
    } else {
        None
    };
    unsafe { libc::close(fd) };
    if let Some(err) = write_err {
        return Err(err);
    }
    if written as usize != content.len() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "short write to procfs file",
        ));
    }
    Ok(())
}

fn run_in_netns(test_name: &str, f: impl FnOnce()) {
    if std::env::var_os(NETNS_ENV).is_some() {
        f();
        return;
    }

    let exe = std::env::current_exe().expect("failed to locate test binary");
    let uid = unsafe { libc::getuid() };
    let gid = unsafe { libc::getgid() };
    let uid_map = format!("0 {uid} 1\n");
    let gid_map = format!("0 {gid} 1\n");

    let mut cmd = Command::new(&exe);
    cmd.args(["--exact", test_name, "--test-threads=1", "--nocapture"])
        .env(NETNS_ENV, "1");

    unsafe {
        cmd.pre_exec(move || {
            if libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNET) != 0 {
                return Err(io::Error::last_os_error());
            }
            write_proc_file(c"/proc/self/setgroups", b"deny")?;
            write_proc_file(c"/proc/self/uid_map", uid_map.as_bytes())?;
            write_proc_file(c"/proc/self/gid_map", gid_map.as_bytes())?;
            Ok(())
        });
    }

    let output = cmd.output().expect(
        "failed to spawn isolated netns test child (unprivileged user namespaces may be disabled)",
    );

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
    let bin = resolve_bin("ip", "IP_BIN");
    let out = Command::new(&bin).args(args).output().unwrap_or_else(|e| {
        panic!(
            "failed to spawn `{} {}`: {e}",
            bin.display(),
            args.join(" ")
        )
    });
    assert!(
        out.status.success(),
        "`{} {}` failed: {}",
        bin.display(),
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn ip_json(args: &[&str]) -> Value {
    let mut full = vec!["-j"];
    full.extend_from_slice(args);
    let out = ip(&full);
    serde_json::from_str(&out).unwrap_or_else(|e| {
        panic!(
            "failed to parse `ip -j {}` JSON (ensure GNU iproute2 is used, or set IP_BIN): {e}\noutput: {out}",
            args.join(" ")
        )
    })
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
