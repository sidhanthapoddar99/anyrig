//! What a person gives for a kept thing: how long, how large, and where files are.

use std::path::PathBuf;

use anyrig_types::{cause::Refusal, kept::DAY};
use jiff::{Timestamp, civil::Date, tz::TimeZone};

/// How long something is kept, as somebody said it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    Days(u32),
    /// Until the end of this day, in this computer's time zone.
    Day(Date),
}

impl Until {
    pub fn moment(self, now: Timestamp) -> Result<Timestamp, Refusal> {
        let wrong = |e: jiff::Error| {
            Refusal::new(
                anyrig_types::cause::Cause::Usage,
                format!("That date cannot be used: {e}"),
                "Write a day such as 2027-01-31, or a number of days such as 30d",
            )
        };
        match self {
            Self::Days(days) => {
                let days = i32::try_from(days).unwrap_or(i32::MAX);
                now.checked_add(DAY * days).map_err(wrong)
            }
            Self::Day(day) => {
                let next = day.tomorrow().map_err(wrong)?;
                Ok(next
                    .to_zoned_datetime(TimeZone::system())
                    .map_err(wrong)?
                    .timestamp())
            }
        }
    }
}

/// Such as `30d`. A bare number is refused, because it could be hours as well.
pub fn days(text: &str) -> Result<Until, String> {
    let days = text
        .strip_suffix('d')
        .and_then(|days| days.parse::<u32>().ok());
    days.filter(|days| *days > 0)
        .map(Until::Days)
        .ok_or_else(|| "write it as a number of days, such as 30d".to_owned())
}

pub fn day(text: &str) -> Result<Until, String> {
    text.parse()
        .map(Until::Day)
        .map_err(|_| "write it as a day, such as 2027-01-31".to_owned())
}

/// Such as `50G` or `2T`, in the units of 1024 that a price counts in.
pub fn size(text: &str) -> Result<u64, String> {
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let power = match unit.to_ascii_lowercase().as_str() {
        "m" | "mb" | "mib" => 20,
        "g" | "gb" | "gib" => 30,
        "t" | "tb" | "tib" => 40,
        _ => return Err("write it with its unit, such as 50G or 2T".to_owned()),
    };
    let number = number.parse::<u64>().ok().filter(|number| *number > 0);
    number
        .and_then(|number| number.checked_mul(1 << power))
        .ok_or_else(|| "write it as a whole number and its unit, such as 50G".to_owned())
}

/// Where files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Here(PathBuf),
    Server { server: String, path: PathBuf },
    Bucket { bucket: String, prefix: String },
}

/// `bucket:<name>/<folder>`, `server:<name>:<path>`, or a path on this computer. A path here that begins with one of
/// these words is written with `./` in front.
pub fn place(text: &str) -> Result<Place, String> {
    if text.is_empty() {
        return Err("it is empty".to_owned());
    }
    if let Some(rest) = text.strip_prefix("bucket:") {
        let (bucket, prefix) = rest.split_once('/').unwrap_or((rest, ""));
        let prefix = prefix.trim_matches('/');
        // A key is a plain text to a bucket, but two slashes or `..` in one lead somewhere else in a folder.
        let is_odd = |part: &str| part.is_empty() || part == "." || part == "..";
        if !prefix.is_empty() && prefix.split('/').any(is_odd) {
            return Err("its folder holds an empty part, . or ..".to_owned());
        }
        return Ok(Place::Bucket {
            bucket: super::super::given::word(bucket)?,
            prefix: prefix.to_owned(),
        });
    }
    if let Some(rest) = text.strip_prefix("server:") {
        let (server, path) = rest
            .split_once(':')
            .ok_or("write it as server:NAME:PATH, such as server:demo:data")?;
        // The steps on the server begin in the user's home, and no shell reads the path.
        let path = path.strip_prefix("~/").unwrap_or(path);
        if path.is_empty() || path == "~" {
            return Err("name a file or a folder on the server".to_owned());
        }
        return Ok(Place::Server {
            server: super::super::given::word(server)?,
            path: PathBuf::from(path),
        });
    }
    Ok(Place::Here(PathBuf::from(text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A size or a time that is read wrong is money, so what is not clear is refused.
    #[test]
    fn a_number_without_its_unit_is_refused() {
        assert_eq!(days("30d"), Ok(Until::Days(30)));
        assert_eq!(size("50G"), Ok(50 << 30));
        for wrong in ["30", "0d", "-3d", "d", "3 d", "30h"] {
            days(wrong).expect_err(wrong);
        }
        for wrong in ["50", "0G", "G", "1.5G", "5X", "99999999999999T"] {
            size(wrong).expect_err(wrong);
        }
    }

    #[test]
    fn a_place_is_a_bucket_a_server_or_a_path_here() {
        let bucket = Place::Bucket {
            bucket: "runs".to_owned(),
            prefix: "a/b".to_owned(),
        };
        assert_eq!(place("bucket:runs/a/b/"), Ok(bucket));
        let server = Place::Server {
            server: "demo".to_owned(),
            path: "data".into(),
        };
        assert_eq!(place("server:demo:~/data"), Ok(server));
        assert_eq!(place("./bucket:x"), Ok(Place::Here("./bucket:x".into())));
        for wrong in [
            "",
            "bucket:",
            "bucket:a/../b",
            "bucket:a/b//c",
            "server:demo",
            "server:demo:",
        ] {
            place(wrong).expect_err(wrong);
        }
    }
}
