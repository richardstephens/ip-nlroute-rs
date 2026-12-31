#![allow(dead_code)]

use ip_nlroute::NetlinkRouteHandle;
use serde_json::Value;
use std::ffi::CStr;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const NETNS_ENV: &str = "IP_NLROUTE_IN_NETNS";
const FALLBACK_BIN_DIRS: &[&str] = &["/usr/sbin", "/sbin", "/usr/bin", "/bin"];

/// Handle to commands and fixtures inside the test's isolated network namespace.
pub struct NetNs;

impl NetNs {
    pub fn open_handle(&self) -> NetlinkRouteHandle {
        NetlinkRouteHandle::open().expect("failed to open NetlinkRouteHandle")
    }

    pub fn ip(&self, args: &[&str]) -> String {
        run_cmd(&resolve_bin("ip", "IP_BIN"), args)
    }

    pub fn ip_json(&self, args: &[&str]) -> Value {
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push("-j");
        full.extend_from_slice(args);
        let out = self.ip(&full);
        serde_json::from_str(&out).unwrap_or_else(|e| {
            panic!(
                "failed to parse `ip -j {}` JSON (ensure GNU iproute2 is used, or set IP_BIN): {e}\noutput: {out}",
                args.join(" ")
            )
        })
    }

    pub fn bridge(&self, args: &[&str]) -> String {
        run_cmd(&resolve_bin("bridge", "BRIDGE_BIN"), args)
    }

    pub fn bridge_json(&self, args: &[&str]) -> Value {
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push("-j");
        full.extend_from_slice(args);
        let out = self.bridge(&full);
        serde_json::from_str(&out).unwrap_or_else(|e| {
            panic!(
                "failed to parse `bridge -j {}` JSON (ensure GNU iproute2 is used, or set BRIDGE_BIN): {e}\noutput: {out}",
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

fn run_cmd(bin: &Path, args: &[&str]) -> String {
    let output = Command::new(bin).args(args).output().unwrap_or_else(|e| {
        panic!(
            "failed to spawn `{} {}`: {e}",
            bin.display(),
            args.join(" ")
        )
    });
    assert!(
        output.status.success(),
        "`{} {}` failed ({}):\nstdout: {}\nstderr: {}",
        bin.display(),
        args.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).unwrap_or_else(|e| {
        panic!(
            "non-UTF-8 stdout from `{} {}`: {e}",
            bin.display(),
            args.join(" ")
        )
    })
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

/// Runs `f` inside a fresh, unprivileged user + network namespace.
///
/// Linux forbids `unshare(CLONE_NEWUSER)` in multi-threaded processes (including
/// Rust's default test runner and `neli::NlRouter`'s background thread), so the
/// outer test invocation re-execs itself and calls `unshare(2)` in `pre_exec`
/// right after `fork(2)` while the child is guaranteed single-threaded.
pub fn run_in_netns(test_name: &str, f: impl FnOnce(&NetNs)) {
    if std::env::var_os(NETNS_ENV).is_some() {
        f(&NetNs);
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
