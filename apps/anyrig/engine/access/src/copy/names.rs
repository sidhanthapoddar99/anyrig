//! Which names never leave this computer, and which ones a server may send.

use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Component, Path},
};

/// The folder in which a push keeps its list and what has not arrived yet, where it cannot stand beside the
/// folder that is copied.
pub(crate) const INSIDE: &str = ".anyrig-copy";

/// Files that show which settings a project needs, without the secrets.
const TEMPLATES: [&[u8]; 3] = [b".env.template", b".env.example", b".env.sample"];

/// What stands behind `prod.env` when it is another file of the same kind. Any other word there may be a
/// program's own, such as in `vite.env.ts`.
const BEHIND: [&[u8]; 15] = [
    b"backup",
    b"bak",
    b"copy",
    b"dev",
    b"development",
    b"local",
    b"old",
    b"orig",
    b"prod",
    b"production",
    b"save",
    b"staging",
    b"swp",
    b"test",
    b"tmp",
];

/// Whether a file or a folder of this name may hold secrets: `.env`, whatever stands behind it, and
/// whatever stands in front of it. A copy that a person or an editor makes of it has the same secrets, such
/// as `prod.env.bak`, `..env.swp` or `.env~`.
pub(crate) fn is_secret(name: &OsStr) -> bool {
    let name = name.as_bytes().to_ascii_lowercase();
    if TEMPLATES.contains(&name.as_slice()) {
        return false;
    }
    let plain = name.strip_suffix(b"~").unwrap_or(&name);
    let mut parts = plain.split(|byte| *byte == b'.').skip(1);
    if parts.any(|part| part == b"env") && parts.all(|part| BEHIND.contains(&part)) {
        return true;
    }
    let behind = name.iter().position(|byte| !b".#".contains(byte));
    let (dots, rest) = name.split_at(behind.unwrap_or(name.len()));
    let its = rest.strip_prefix(b"envrc").or(rest.strip_prefix(b"env"));
    dots.contains(&b'.')
        && its.is_some_and(|its| its.first().is_none_or(|c| !c.is_ascii_alphabetic()))
}

/// Whether some part of the path is such a name.
pub(crate) fn holds_a_secret(path: &Path) -> bool {
    path.iter().any(is_secret)
}

/// Whether anyrig keeps its own things under this name on a server.
pub(crate) fn is_own(name: &OsStr) -> bool {
    let name = name.as_bytes();
    name == INSIDE.as_bytes() || (name.starts_with(b".") && name.ends_with(b".anyrig"))
}

/// Git's own folder, or the file that stands for it in a second checkout.
pub(crate) fn is_git(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(".git")
}

/// Whether the path stays inside the folder that it begins in: no `/` in front, and no `..`.
pub(crate) fn stays_inside(path: &Path) -> bool {
    path.components()
        .all(|part| matches!(part, Component::Normal(_)))
        && !path.as_os_str().is_empty()
}

/// Whether a link stays inside the folder that is copied, however it is followed. `depth` is how many folders
/// it stands in.
///
/// Every `..` has to come first, because one behind a name would go up from where that name leads, and that
/// may be another link.
pub(crate) fn link_stays_inside(target: &Path, depth: usize) -> bool {
    let mut parts = target
        .components()
        .filter(|part| *part != Component::CurDir);
    let mut ups = 0;
    let mut has_name = false;
    let is_plain = parts.all(|part| match part {
        Component::ParentDir if !has_name => {
            ups += 1;
            true
        }
        Component::Normal(_) => {
            has_name = true;
            true
        }
        _ => false,
    });
    is_plain && ups <= depth && !target.as_os_str().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_secrets_is_known_by_any_of_its_names() {
        for name in [
            ".env",
            ".ENV",
            ".Env",
            ".env.local",
            ".env.production",
            ".ENV.Local",
            "prod.env",
            "PROD.ENV",
            ".envrc",
            ".envrc.local",
            ".env~",
            "prod.env~",
            ".env-old",
            ".env_backup",
            "..env.swp",
            "#.env#",
            ".#.env",
            ".env.example.local",
            ".env.",
            ".env1",
            ".env2.local",
            "prod.env.bak",
            "prod.env.local.old",
            "my.prod.env.copy~",
        ] {
            assert!(is_secret(name.as_ref()), "{name}");
        }
        for name in [
            ".env.template",
            ".env.example",
            ".env.sample",
            ".ENV.EXAMPLE",
            "env",
            "env.py",
            "environment",
            ".environment",
            ".envoy.yaml",
            "envrc",
            "vite-env.d.ts",
            "dotenv",
            "vite.env.ts",
            "process.env.d.ts",
            "a.env.local.ts",
            "env.local",
            "...",
            "",
        ] {
            assert!(!is_secret(name.as_ref()), "{name}");
        }
        assert!(holds_a_secret("a/.env/lib".as_ref()));
        assert!(!holds_a_secret("a/env/lib".as_ref()));
    }

    #[test]
    fn a_link_stays_inside_only_when_no_way_of_following_it_leaves() {
        for (target, depth) in [
            ("a", 0),
            ("a/b", 0),
            ("./a", 0),
            ("..", 1),
            ("../a", 1),
            ("../../a", 2),
            (".", 0),
        ] {
            assert!(link_stays_inside(target.as_ref(), depth), "{target}");
        }
        for (target, depth) in [
            ("/etc/passwd", 9),
            ("/", 9),
            ("..", 0),
            ("../a", 0),
            ("../../a", 1),
            // `a` may be a link to the folder it stands in, and then this is outside.
            ("a/../b", 0),
            ("a/..", 3),
            ("", 0),
        ] {
            assert!(!link_stays_inside(target.as_ref(), depth), "{target}");
        }
    }

    #[test]
    fn a_path_stays_inside_without_a_way_up() {
        assert!(stays_inside("a/..b/c".as_ref()));
        for path in ["", "/a", "../a", "a/../b", "..", "/"] {
            assert!(!stays_inside(path.as_ref()), "{path}");
        }
    }
}
