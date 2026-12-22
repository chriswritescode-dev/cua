// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Cua AI, Inc.

pub(crate) const INSTALLER_SCRIPT: &str = include_str!("../../../../scripts/install-package.sh");

/// Something other than Driver's own installer updates this executable, so
/// Driver's update check, `update --apply` and channel commands refuse and
/// point at it instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UpdateOwner {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Pacman,
    /// The app that carries this driver in its `Contents/Helpers`, by name
    /// (`Cua Spaces`). The driver updates with the app; the standalone
    /// installer would add a second driver beside it.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    HostApp(String),
    /// The `cua-driver` Python package, which carries its own executable. The
    /// standalone installer writes somewhere else, so it would report success
    /// while the package's copy, usually first on PATH, stays old.
    PythonPackage,
}

impl UpdateOwner {
    pub(crate) fn guidance(&self) -> String {
        match self {
            Self::Pacman => {
                "This executable is managed by pacman. Update with `sudo pacman -Syu`; \
                 release selection and availability are controlled by your package repository. \
                 The upstream installer and stable/nightly channel switching are disabled."
                    .to_owned()
            }
            Self::HostApp(app) => format!(
                "This Cua Driver is part of {app} and updates with it. Update {app} itself \
                 (in Cua Spaces: Cua Spaces > Check for Updates…). The standalone installer and \
                 stable/nightly channel switching are disabled, so a second driver is never \
                 installed beside it."
            ),
            Self::PythonPackage => {
                "This Cua Driver was installed as a Python package. Update it in the same Python \
                 environment with `python -m pip install --upgrade cua-driver`. The standalone \
                 installer and stable/nightly channel switching are disabled, because they would \
                 add a second driver and leave this one unchanged."
                    .to_owned()
            }
        }
    }
}

/// Only positive ownership disables the upstream updater. Missing pacman,
/// failed queries, and unresolved paths retain unmanaged behavior.
pub(crate) fn update_owner() -> Option<UpdateOwner> {
    if in_python_package(&std::env::current_exe().ok()?) {
        return Some(UpdateOwner::PythonPackage);
    }
    #[cfg(target_os = "macos")]
    {
        let executable = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
        host_app(&executable).map(UpdateOwner::HostApp)
    }
    #[cfg(target_os = "linux")]
    {
        let executable = std::env::current_exe().ok()?;
        pacman_owns_executable(
            &executable,
            std::path::Path::new("/usr/bin/pacman"),
            PACMAN_QUERY_TIMEOUT,
        )
        .then_some(UpdateOwner::Pacman)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

/// The `<App>` of `<App>.app/Contents/Helpers/<executable>`: the app that
/// ships this executable as a helper. Driver's own apps keep theirs in
/// `Contents/MacOS`.
#[cfg(any(target_os = "macos", test))]
fn host_app(path: &std::path::Path) -> Option<String> {
    let mut parents = path.ancestors().skip(1).map(|dir| dir.file_name());
    let helpers = parents.next().flatten()?;
    let contents = parents.next().flatten()?;
    let app = parents.next().flatten()?.to_str()?.strip_suffix(".app")?;
    (helpers == "Helpers" && contents == "Contents" && !app.is_empty()).then(|| app.to_owned())
}

/// Whether this is `cua_driver/bin/<executable>` of an importable package.
fn in_python_package(executable: &std::path::Path) -> bool {
    let Some(bin) = executable.parent() else {
        return false;
    };
    let Some(package) = bin.parent() else {
        return false;
    };
    bin.file_name().is_some_and(|name| name == "bin")
        && package.file_name().is_some_and(|name| name == "cua_driver")
        && package.join("__init__.py").is_file()
}

/// How long one ownership query may run before the install counts as unmanaged.
#[cfg(any(target_os = "linux", all(test, unix)))]
const PACMAN_QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);

#[cfg(any(target_os = "linux", all(test, unix)))]
fn pacman_owns_executable(
    executable: &std::path::Path,
    pacman: &std::path::Path,
    timeout: std::time::Duration,
) -> bool {
    if pacman_owns_path(executable, pacman, timeout) {
        return true;
    }
    executable.canonicalize().is_ok_and(|resolved| {
        resolved != executable && pacman_owns_path(&resolved, pacman, timeout)
    })
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn pacman_owns_path(
    path: &std::path::Path,
    pacman: &std::path::Path,
    timeout: std::time::Duration,
) -> bool {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    // A just-written executable is briefly ETXTBSY while a concurrent fork
    // still holds its write descriptor; that is not an answer, so retry.
    let mut attempts = 0;
    let mut child = loop {
        match Command::new(pacman)
            .args(["-Qoq", "--"])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => break child,
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy && attempts < 20 =>
            {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return false,
        }
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Rebuild instruction for the current target, run from the repository root.
pub(crate) fn rebuild_instruction() -> String {
    #[cfg(windows)]
    {
        "git pull; libs\\cua-driver\\scripts\\install-local.ps1".to_owned()
    }
    #[cfg(not(windows))]
    {
        "git pull && libs/cua-driver/scripts/install-local.sh".to_owned()
    }
}

pub(crate) const fn supports_package_install() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

pub(crate) fn install_package(
    version: &str,
    json: bool,
) -> std::io::Result<std::process::ExitStatus> {
    install_package_with_owner(version, json, update_owner())
}

fn install_package_with_owner(
    version: &str,
    json: bool,
    owner: Option<UpdateOwner>,
) -> std::io::Result<std::process::ExitStatus> {
    if let Some(owner) = owner {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            owner.guidance(),
        ));
    }
    if !supports_package_install() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "package installation is supported only on Apple Silicon macOS",
        ));
    }
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("bash")
        .arg("-s")
        .env("CUA_DRIVER_PACKAGE_VERSION", version)
        .stdin(Stdio::piped())
        .stdout(if json {
            stderr_stdout()
        } else {
            Stdio::inherit()
        })
        .stderr(Stdio::inherit())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(error) = stdin.write_all(INSTALLER_SCRIPT.as_bytes()) {
            let _ = child.wait();
            return Err(error);
        }
    }
    child.wait()
}

#[cfg(unix)]
fn stderr_stdout() -> std::process::Stdio {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::process::Stdio;
    let fd = unsafe { libc::dup(std::io::stderr().as_raw_fd()) };
    if fd >= 0 {
        unsafe { Stdio::from_raw_fd(fd) }
    } else {
        Stdio::inherit()
    }
}

#[cfg(not(unix))]
fn stderr_stdout() -> std::process::Stdio {
    std::process::Stdio::inherit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_installer_script_is_present_and_checks_the_signing_requirement() {
        assert!(!INSTALLER_SCRIPT.is_empty());
        assert!(INSTALLER_SCRIPT.contains(
            "requirement='identifier \"com.trycua.driver.local\" and certificate leaf = H\"3815f5a0dc5cd4d67ee25b10525d03ebf63babda\"'"
        ));
        assert!(INSTALLER_SCRIPT.contains("codesign --verify --deep --strict -R=\"$requirement\""));
    }

    #[test]
    fn managed_install_never_starts_the_installer() {
        for (owner, guidance) in [
            (UpdateOwner::Pacman, "sudo pacman -Syu"),
            (
                UpdateOwner::HostApp("Other".to_owned()),
                "part of Other and updates with it",
            ),
            (
                UpdateOwner::PythonPackage,
                "python -m pip install --upgrade cua-driver",
            ),
        ] {
            let error = install_package_with_owner("0.84.1", false, Some(owner)).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
            assert!(error.to_string().contains(guidance));
        }
    }

    #[test]
    fn only_a_helper_inside_an_app_is_owned_by_that_app() {
        use std::path::Path;
        for (path, app) in [
            (
                "/Applications/Cua Spaces.app/Contents/Helpers/cua-driver",
                Some("Cua Spaces"),
            ),
            (
                "/Users/me/Applications/Cua Spaces Local.app/Contents/Helpers/cua-driver",
                Some("Cua Spaces Local"),
            ),
            (
                "/Applications/Other.app/Contents/Helpers/cua-driver",
                Some("Other"),
            ),
            (
                "/Applications/CuaDriver.app/Contents/MacOS/cua-driver",
                None,
            ),
            ("/Users/me/.local/bin/cua-driver", None),
            ("/Applications/Helpers/Contents/Helpers/cua-driver", None),
            ("/opt/.app/Contents/Helpers/cua-driver", None),
            ("cua-driver", None),
        ] {
            assert_eq!(host_app(Path::new(path)).as_deref(), app, "{path}");
        }
    }

    #[test]
    fn rebuild_instruction_names_the_local_installer() {
        let instruction = rebuild_instruction();
        assert!(instruction.starts_with("git pull"));
        #[cfg(windows)]
        assert!(instruction.contains("install-local.ps1"));
        #[cfg(not(windows))]
        assert!(instruction.contains("install-local.sh"));
    }

    /// Room for a fake pacman to answer on a loaded test host. The shipped
    /// bound is checked by the hung-query case below.
    #[cfg(unix)]
    const ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

    #[cfg(unix)]
    fn fake_pacman(root: &std::path::Path, script: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = root.join("pacman");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn ownership_requires_successful_query_with_literal_path() {
        let root = tempfile::tempdir().unwrap();
        let pacman = fake_pacman(
            root.path(),
            "[ \"$1\" = -Qoq ] && [ \"$2\" = -- ] && [ \"$3\" = '/usr/bin/driver ; $(false)' ]",
        );
        assert!(pacman_owns_executable(
            std::path::Path::new("/usr/bin/driver ; $(false)"),
            &pacman,
            ANSWER_TIMEOUT
        ));
        assert!(!pacman_owns_executable(
            std::path::Path::new("/usr/bin/unmanaged"),
            &pacman,
            ANSWER_TIMEOUT
        ));
    }

    #[cfg(unix)]
    #[test]
    fn ownership_queries_symlink_target() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("packaged-driver");
        std::fs::write(&target, "fixture").unwrap();
        let link = root.path().join("driver");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let pacman = fake_pacman(
            root.path(),
            "case \"$3\" in */packaged-driver) exit 0;; *) exit 1;; esac",
        );
        assert!(pacman_owns_executable(&link, &pacman, ANSWER_TIMEOUT));
    }

    #[cfg(unix)]
    #[test]
    fn missing_failed_and_timed_out_queries_are_not_ownership() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("missing-driver");
        assert!(!pacman_owns_executable(
            &executable,
            &root.path().join("missing-pacman"),
            ANSWER_TIMEOUT
        ));
        let pacman = fake_pacman(root.path(), "exit 2");
        assert!(!pacman_owns_executable(
            &executable,
            &pacman,
            ANSWER_TIMEOUT
        ));
        fake_pacman(root.path(), "while :; do :; done");
        let started = std::time::Instant::now();
        assert!(!pacman_owns_executable(
            &executable,
            &pacman,
            PACMAN_QUERY_TIMEOUT
        ));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
