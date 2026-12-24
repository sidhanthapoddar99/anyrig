//! Which release to install: the newest with a file for this system, or the one a person names.

use crate::error::{Error, Result};
use crate::fetch::{self, Patience};
use crate::source::{Source, archive};
use semver::Version;
use serde::Deserialize;

/// One release with a file for this system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The name of this system's file.
    pub(crate) archive: String,
}

/// One release in GitHub's list.
#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

/// Reads a version a person typed. `v0.1.0` counts too. A version with a suffix, such as
/// `0.1.0-rc1`, is a try that is never released, so it does not count.
pub fn version(text: &str) -> Result<Version> {
    let text = text.trim();
    plain_version(text.strip_prefix('v').unwrap_or(text))
        .ok_or_else(|| Error::NotAVersion(text.to_owned()))
}

/// The quiet look: the newest release with a file for this system, or none. It asks once and waits
/// at most five seconds, so call it when a command has printed its answer, never in the middle of one.
pub fn look(source: &Source) -> Result<Option<Version>> {
    let list = fetch::list(source, Patience::Short)?.unwrap_or_else(|| "[]".to_owned());
    Ok(newest_in(source, &list)?.map(|release| release.version))
}

pub(crate) fn newest(source: &Source) -> Result<Release> {
    let list = fetch::list(source, Patience::Long)?.unwrap_or_else(|| "[]".to_owned());
    newest_in(source, &list)?.ok_or_else(|| {
        Error::NoRelease(format!(
            "no release of anyrig has a file for this system ({} {})",
            std::env::consts::OS,
            std::env::consts::ARCH
        ))
    })
}

pub(crate) fn named(version: &Version) -> Result<Release> {
    let archive = archive(version).ok_or_else(|| {
        Error::NoRelease(format!(
            "no release of anyrig is built for this system ({} {})",
            std::env::consts::OS,
            std::env::consts::ARCH
        ))
    })?;
    Ok(Release {
        version: version.clone(),
        archive,
    })
}

/// The SHA-256 the release names for this system's file, in lower-case hex. A release without one
/// cannot be checked, so it cannot be installed.
pub(crate) fn sum(source: &Source, release: &Release) -> Result<String> {
    let Release { version, archive } = release;
    let sums = fetch::text(source, &source.file(version, "SHA256SUMS"))?;
    let sums = sums.ok_or_else(|| {
        Error::NoRelease(format!("there is no release {version} with a SHA256SUMS"))
    })?;
    sum_in(&sums, archive).ok_or_else(|| {
        Error::NoRelease(format!(
            "anyrig {version} has no file for this system ({archive})"
        ))
    })
}

fn newest_in(source: &Source, list: &str) -> Result<Option<Release>> {
    let listed: Vec<Listed> = serde_json::from_str(list).map_err(|error| {
        fetch::unreadable(&source.list, format!("it is no list of releases: {error}"))
    })?;
    let fits = |one: &Listed| {
        if one.draft || one.prerelease {
            return None;
        }
        let version = plain_version(one.tag_name.strip_prefix('v')?)?;
        let archive = archive(&version)?;
        let here = one.assets.iter().any(|asset| asset.name == archive);
        here.then_some(Release { version, archive })
    };
    let releases = listed.iter().filter_map(fits);
    Ok(releases.max_by(|one, other| one.version.cmp(&other.version)))
}

fn plain_version(text: &str) -> Option<Version> {
    let version = Version::parse(text).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some(version)
}

/// The sum a SHA256SUMS file names for the whole name of `archive`.
fn sum_in(sums: &str, archive: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim();
        let same = name == archive || name.strip_prefix('*') == Some(archive);
        let is_sum = sum.len() == 64 && sum.bytes().all(|byte| byte.is_ascii_hexdigit());
        (same && is_sum).then(|| sum.to_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_version_is_read_with_or_without_its_v() {
        assert_eq!(version(" v0.10.2 ").expect("one"), Version::new(0, 10, 2));
        for wrong in ["", "latest", "0.1", "0.1.0-rc1", "0.1.0+x", "../0.1.0"] {
            assert!(version(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_newest_release_is_the_highest_that_is_real_and_has_this_systems_file() {
        let one = |tag: &str, more: &str| {
            let version = version(tag).map(|version| archive(&version).unwrap_or_default());
            let file = version.unwrap_or_else(|_| "other".to_owned());
            format!(r#"{{"tag_name": "{tag}", "assets": [{{"name": "{file}"}}]{more}}}"#)
        };
        let list = [
            one("v0.9.0", ""),
            one("v0.10.0", r#", "body": "a } in { words""#),
            one("v0.12.0", r#", "draft": true"#),
            one("v0.11.0", r#", "prerelease": true"#),
            one("v0.11.1-rc1", ""),
            one("nightly", ""),
            r#"{"tag_name": "v0.13.0", "assets": [{"name": "anyrig-0.13.0-plan9-amd64.tar.gz"}]}"#
                .to_owned(),
        ]
        .join(",");
        let source = Source::at("/r");
        let newest = newest_in(&source, &format!("[{list}]")).expect("a list");
        assert_eq!(newest.map(|one| one.version), Some(Version::new(0, 10, 0)));
        assert_eq!(newest_in(&source, "[]").expect("a list"), None);
        assert!(newest_in(&source, "<html>").is_err(), "a page is no list");
    }

    #[test]
    fn a_sum_is_found_by_the_whole_name_of_its_file() {
        let sum = "AB".repeat(32);
        let sums = format!("{sum}  other-x.tar.gz\n{sum} *x.tar.gz\nzz  y.tar.gz\n");
        assert_eq!(sum_in(&sums, "x.tar.gz"), Some("ab".repeat(32)));
        assert_eq!(sum_in(&sums, "y.tar.gz"), None, "not a sum");
        assert_eq!(sum_in(&sums, "tar.gz"), None);
    }
}
