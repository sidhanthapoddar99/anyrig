//! Where the releases are, and the name of this system's file in each.

use semver::Version;

/// Names another place for the releases than GitHub: a folder, or the address of a server.
pub const RELEASES_ENV: &str = "ANYRIG_RELEASES";

const GITHUB: &str = "https://github.com/sidhanthapoddar99/anyrig/releases";
const GITHUB_LIST: &str =
    "https://api.github.com/repos/sidhanthapoddar99/anyrig/releases?per_page=100";

/// Where the releases are. A place holds `list.json`, the list GitHub's API gives, and
/// `download/v<version>/` with the files of one release and their `SHA256SUMS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    base: String,
    pub(crate) list: String,
    /// It is GitHub, which is read over https alone, and the only place a GitHub token goes to.
    pub(crate) github: bool,
}

impl Source {
    /// The place `ANYRIG_RELEASES` names, else GitHub.
    pub fn of_this_process() -> Self {
        match std::env::var(RELEASES_ENV) {
            Ok(place) if !place.trim().is_empty() => Self::at(&place),
            _ => Self::github(),
        }
    }

    pub fn github() -> Self {
        Self {
            base: GITHUB.to_owned(),
            list: GITHUB_LIST.to_owned(),
            github: true,
        }
    }

    /// A folder, or the address of a server, laid out as [`Source`] says.
    pub fn at(place: &str) -> Self {
        let place = place.trim().trim_end_matches('/');
        let base = match place.contains("://") {
            true => place.to_owned(),
            false => file_url(place),
        };
        Self {
            list: format!("{base}/list.json"),
            base,
            github: false,
        }
    }

    /// The address of one file of one release.
    pub(crate) fn file(&self, version: &Version, name: &str) -> String {
        format!("{}/download/v{version}/{name}", self.base)
    }
}

/// A folder's path as an address `curl` takes.
fn file_url(path: &str) -> String {
    let mut url = String::from("file://");
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-' | b'~' => {
                url.push(char::from(byte));
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

/// The name of this system's file in the release of `version`, or `None` on a system no release is
/// built for. The release workflow and the installer use the same names, so the three change together.
pub(crate) fn archive(version: &Version) -> Option<String> {
    let os = match std::env::consts::OS {
        "linux" => "linux",
        "macos" => "darwin",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(format!("anyrig-{version}-{os}-{arch}.tar.gz"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_becomes_an_address_and_an_address_stays() {
        assert_eq!(Source::at("/a b/c%/").list, "file:///a%20b/c%25/list.json");
        let server = Source::at("http://127.0.0.1:9/releases/");
        assert_eq!(
            server.file(&Version::new(0, 1, 0), "SHA256SUMS"),
            "http://127.0.0.1:9/releases/download/v0.1.0/SHA256SUMS"
        );
        assert!(!server.github && Source::github().github);
    }
}
