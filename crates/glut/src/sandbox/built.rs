//! The folders a build fills in the owner's project: all that a command which only reads there may write
//! ([`super::Policy::reading`]). `cargo test` or a linter's cache works on; a source stays as it is.

use std::path::Path;

use crate::paths::Real as _;

/// A build's folders by name, each with the files that make it one where they lie beside it: a project may call a
/// folder of its own `build`. One without such files says it by its name alone.
const BUILT: [(&str, &[&str]); 25] = [
    ("target", &["Cargo.toml", "pom.xml", "build.sbt"]),
    (
        "build",
        &[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
            "pubspec.yaml",
        ],
    ),
    (".gradle", &[]),
    (".build", &["Package.swift"]),
    ("zig-out", &["build.zig"]),
    ("zig-cache", &["build.zig"]),
    (".zig-cache", &["build.zig"]),
    ("_build", &["mix.exs", "dune-project"]),
    (".dart_tool", &["pubspec.yaml"]),
    ("obj", &["Directory.Build.props", "packages.lock.json"]),
    (".svelte-kit", &["package.json"]),
    (".next", &["package.json"]),
    (".nuxt", &["package.json"]),
    (".output", &["package.json"]),
    (".angular", &["package.json"]),
    (".astro", &["package.json"]),
    (".turbo", &["package.json"]),
    (".parcel-cache", &["package.json"]),
    (".pytest_cache", &[]),
    (".ruff_cache", &[]),
    (".mypy_cache", &[]),
    (".hypothesis", &[]),
    (".tox", &["tox.ini", "pyproject.toml", "setup.cfg"]),
    (".nox", &["noxfile.py"]),
    ("__pycache__", &[]),
];

/// Where the tools of a JavaScript project keep what they made, inside [`super::PACKAGES`].
pub(super) const IN_PACKAGES: [&str; 3] = [".cache", ".vite", ".vite-temp"];

fn is_file(path: &Path) -> bool {
    path.look().is_some_and(|meta| meta.is_file())
}

/// Whether the folder `name` in `dir` is one a build fills.
pub(super) fn is_built(dir: &Path, name: &str) -> bool {
    BUILT.iter().any(|(built, beside)| {
        *built == name && (beside.is_empty() || beside.iter().any(|file| is_file(&dir.join(file))))
    })
}

/// Whether `path` is a folder a build fills, or lies in one.
pub(super) fn lies_in_one(path: &Path) -> bool {
    path.ancestors().any(|part| {
        let name = part.file_name().map(|name| name.to_string_lossy());
        name.is_some_and(|name| {
            IN_PACKAGES.contains(&&*name) || part.parent().is_some_and(|dir| is_built(dir, &name))
        })
    })
}

/// Makes the build folders `top`'s tools would, where they are missing: a command that only reads makes none beside
/// the sources, and Linux binds only what is there. Empty ones, which git does not see.
pub fn make_ready(top: &Path) {
    // Never through a link: what stands there already, whatever it is, is left as it is.
    let make = |folder: &Path| {
        let _ = std::fs::create_dir(folder);
    };
    if is_file(&top.join("Cargo.toml")) {
        make(&top.join("target"));
    }
    let packages = top.join(super::PACKAGES);
    if std::fs::symlink_metadata(&packages).is_ok_and(|meta| meta.is_dir()) {
        for name in IN_PACKAGES {
            make(&packages.join(name));
        }
    }
}
