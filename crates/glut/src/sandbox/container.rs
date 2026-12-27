//! Whether Glut runs in a container that holds what its own sandbox would (`glut run --container`).
//!
//! A throwaway container — a CI job, a benchmark's task — rarely lets a program make the namespaces Glut's sandbox
//! needs, and nobody sits there to answer what Glut asks without one. The owner may then name the container as the
//! fence. It is taken only where one is found, and never one that shares the machine it runs on: a flag copied from a
//! CI script must not take the fence away on a desk.

use std::fmt;
use std::path::Path;

/// What Docker and Podman leave in the containers they make. Only root writes there, so on a machine where Glut finds
/// neither, root can say that it is one.
const MARKS: [&str; 2] = [".dockerenv", "run/.containerenv"];

/// The mounts an engine makes in a container, and how its folders on the machine are called in them: Kubernetes'
/// containerd leaves no mark of its own.
const ENGINES_MOUNTS: [&str; 4] = ["/", "/etc/hostname", "/etc/hosts", "/etc/resolv.conf"];
const ENGINES_FOLDERS: [&str; 4] = [
    "/docker/",
    "containerd",
    "/containers/storage/",
    "/kubelet/pods/",
];

/// The whole machine, where Toolbx and Distrobox mount it: their containers work in the owner's own home.
const MACHINE: [&str; 2] = ["run/.toolboxenv", "run/host/etc"];

/// An engine's socket: who reaches it starts a container with the whole machine in it.
const SOCKETS: [&str; 6] = [
    "run/docker.sock",
    "var/run/docker.sock",
    "run/podman/podman.sock",
    "run/containerd/containerd.sock",
    "run/k3s/containerd/containerd.sock",
    "run/crio/crio.sock",
];
/// The same below `run/user/<uid>`, where an engine runs without root.
const USERS_SOCKETS: [&str; 2] = ["docker.sock", "podman/podman.sock"];
/// The variables that name an engine elsewhere (Docker in Docker, a remote one).
const ENGINES_VARIABLES: [&str; 2] = ["DOCKER_HOST", "CONTAINER_HOST"];

/// Why the place Glut runs in is no fence.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoFence {
    /// Not Linux: Glut runs on the machine itself.
    NotLinux,
    NoContainer,
    /// The container shows the machine's own files.
    Machine,
    /// The container reaches an engine: its socket, or the variable that names it.
    Engine(String),
}

impl fmt::Display for NoFence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoFence::NotLinux => write!(
                f,
                "only in a Linux container; here Glut runs on the machine itself, where its sandbox is the fence"
            ),
            NoFence::NoContainer => write!(
                f,
                "Glut finds no container around it. If this is one it does not know, root says so in it: \
                 touch /run/.containerenv"
            ),
            NoFence::Machine => write!(
                f,
                "this container works on the machine's own files (Toolbx, Distrobox): it holds nothing back"
            ),
            NoFence::Engine(way) => write!(
                f,
                "{way} leads to a container engine: whoever reaches it starts containers on the machine, so this one \
                 holds nothing back"
            ),
        }
    }
}

/// Whether Glut runs in a container of its own.
///
/// # Errors
///
/// Why not.
pub(crate) fn check() -> Result<(), NoFence> {
    if !cfg!(target_os = "linux") {
        return Err(NoFence::NotLinux);
    }
    // Unreadable counts as none: the marks alone say then whether there is a container.
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    look(Path::new("/"), &mounts)?;
    match ENGINES_VARIABLES
        .iter()
        .find(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
    {
        Some(name) => Err(NoFence::Engine((*name).to_owned())),
        None => Ok(()),
    }
}

/// [`check`] below `root`, with what `/proc/self/mountinfo` says.
fn look(root: &Path, mounts: &str) -> Result<(), NoFence> {
    let there = |name: &str| root.join(name).exists();
    if !MARKS.into_iter().any(there) && !mounts.lines().any(is_engines) {
        return Err(NoFence::NoContainer);
    }
    if MACHINE.into_iter().any(there) {
        return Err(NoFence::Machine);
    }
    match SOCKETS.into_iter().find(|socket| there(socket)) {
        Some(socket) => Err(NoFence::Engine(format!("/{socket}"))),
        None => users_socket(root).map_or(Ok(()), |socket| Err(NoFence::Engine(socket))),
    }
}

/// An engine's socket one of the users has for themselves.
fn users_socket(root: &Path) -> Option<String> {
    let users = std::fs::read_dir(root.join("run/user")).ok()?;
    users.flatten().find_map(|user| {
        let socket = USERS_SOCKETS
            .iter()
            .find(|socket| user.path().join(socket).exists())?;
        let id = user.file_name();
        Some(format!("/run/user/{}/{socket}", id.to_string_lossy()))
    })
}

/// Whether a line of `mountinfo` is a mount an engine made for a container — not one of a container's that the machine
/// shows, which lies elsewhere than [`ENGINES_MOUNTS`].
fn is_engines(line: &str) -> bool {
    line.split(' ')
        .nth(4)
        .is_some_and(|point| ENGINES_MOUNTS.contains(&point))
        && ENGINES_FOLDERS.iter().any(|folder| line.contains(folder))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const DESK: &str = "29 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw\n\
                        601 29 0:62 / /var/lib/docker/overlay2/ab/merged rw - overlay overlay rw,lowerdir=/var/lib/docker/overlay2/l/A";

    fn place(name: &str, files: &[&str]) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("glut-container-{name}-{}", std::process::id()));
        crate::own::goes_with_the_test(&root);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        root
    }

    fn judged(name: &str, files: &[&str], mounts: &str) -> Result<(), NoFence> {
        let root = place(name, files);
        let said = look(&root, mounts);
        std::fs::remove_dir_all(root).unwrap();
        said
    }

    #[test]
    fn a_container_is_known_by_its_mark_or_its_engines_mounts() {
        assert_eq!(judged("docker", &[".dockerenv"], ""), Ok(()));
        assert_eq!(judged("podman", &["run/.containerenv"], ""), Ok(()));
        for mount in [
            "133 81 0:63 / / rw,relatime - overlay overlay rw,lowerdir=/var/lib/containerd/io.containerd.snapshotter/1/fs",
            "912 900 8:1 /var/lib/kubelet/pods/0a/etc-hosts /etc/hosts rw - ext4 /dev/sda1 rw",
            "77 60 254:1 /docker/containers/0a/hostname /etc/hostname rw - ext4 /dev/vda1 rw",
        ] {
            assert_eq!(judged("mounts", &[], mount), Ok(()), "{mount}");
        }
    }

    #[test]
    fn a_machine_is_none_even_with_containers_running_on_it() {
        assert_eq!(judged("desk", &[], DESK), Err(NoFence::NoContainer));
        assert_eq!(judged("bare", &[], ""), Err(NoFence::NoContainer));
        // An engine's socket says nothing of a container around Glut: the desk that runs it has one.
        assert_eq!(
            judged("engine", &["run/docker.sock"], DESK),
            Err(NoFence::NoContainer)
        );
    }

    #[test]
    fn a_container_that_shares_the_machine_is_no_fence() {
        let toolbox = ["run/.containerenv", "run/.toolboxenv"];
        assert_eq!(judged("toolbox", &toolbox, ""), Err(NoFence::Machine));
        let distrobox = ["run/.containerenv", "run/host/etc/os-release"];
        assert_eq!(judged("distrobox", &distrobox, ""), Err(NoFence::Machine));
        let users = ["run/user/1000/docker.sock", "run/user/0/podman/podman.sock"];
        for socket in SOCKETS.into_iter().chain(users) {
            assert_eq!(
                judged("socket", &[".dockerenv", socket], ""),
                Err(NoFence::Engine(format!("/{socket}")))
            );
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn a_mac_is_never_one() {
        assert_eq!(check(), Err(NoFence::NotLinux));
    }
}
