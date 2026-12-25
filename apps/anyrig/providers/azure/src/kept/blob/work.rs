//! The files in a bucket: the list of them, their end, and one that came in pieces.

use anyrig_base::random;
use anyrig_http::Answer;
use anyrig_provider_contract::{Failure, FailureKind, Object, Page};
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::{Timestamp, fmt::rfc2822};
use roxmltree::{Document, Node};

use super::{
    Place,
    sign::{VERSION, path},
};
use crate::{
    call::{Caller, Sent},
    login::Audience,
    refused::{Refused, unreadable},
    value::encode,
};

const NO_FILE: &[&str] = &["BlobNotFound", "ContainerNotFound"];
/// Azure makes a file of at most so many pieces.
const PIECES: u32 = 50_000;

impl<'a> Sent<'a> {
    /// A request to a storage account. Its token is another one than that for the rest of Azure.
    pub(super) fn storage(
        method: &'static str,
        host: &'a str,
        path: String,
        now: Timestamp,
        what: &'a str,
    ) -> Self {
        let date = now.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string();
        Self {
            method,
            host,
            path,
            headers: vec![("x-ms-version", VERSION.to_owned()), ("x-ms-date", date)],
            body: Vec::new(),
            audience: Some(Audience::Storage),
            what,
            is_once: false,
        }
    }
}

/// The name of a new copy in pieces.
pub(super) fn new_copy() -> Result<String, Failure> {
    let bytes = random::bytes::<8>();
    let bytes = bytes.map_err(|why| Failure::new(FailureKind::Unsupported, why.message))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The name of one piece. All names of one file have the same length, as Azure wants it.
fn piece(copy: &str, number: u32) -> Result<String, Failure> {
    let is_copy = copy.len() == 16 && copy.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_copy || !(1..=PIECES).contains(&number) {
        let why = format!(
            "There is no piece {number} of the copy {copy:?}. Azure takes {PIECES} at most"
        );
        return Err(
            Failure::new(FailureKind::Unsupported, why).with_fix("Send the file in larger pieces")
        );
    }
    Ok(STANDARD.encode(format!("{copy}-{number:05}")))
}

/// What a signed address needs to take one piece.
pub(super) fn piece_query(copy: &str, number: u32) -> Result<String, Failure> {
    Ok(format!(
        "&comp=block&blockid={}",
        encode(&piece(copy, number)?)
    ))
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|child| child.has_tag_name(name))
}

fn word<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)?.text()
}

fn read_page(text: &str) -> Result<Page<Object>, String> {
    let document = Document::parse(text.trim_start_matches('\u{feff}'));
    let document = document.map_err(|why| why.to_string())?;
    let root = document.root_element();
    let blobs = child(root, "Blobs").ok_or("it has no list")?;
    let mut items = Vec::new();
    for blob in blobs.children().filter(|node| node.has_tag_name("Blob")) {
        let name = child(blob, "Name").ok_or("a file has no name")?;
        if name.attribute("Encoded") == Some("true") {
            // Its name has a letter that XML cannot hold. Another name in its place could delete a wrong file.
            return Err("a file has a name that cannot be read".to_owned());
        }
        let about = child(blob, "Properties").ok_or("a file has no size")?;
        let bytes = word(about, "Content-Length").and_then(|bytes| bytes.parse().ok());
        let changed_at = word(about, "Last-Modified").and_then(|at| rfc2822::parse(at).ok());
        items.push(Object {
            key: name.text().unwrap_or_default().to_owned(),
            bytes: bytes.ok_or("a file has no size")?,
            changed_at: changed_at.map(|at| at.timestamp()),
        });
    }
    let next = word(root, "NextMarker").filter(|next| !next.is_empty());
    Ok(Page {
        items,
        next: next.map(str::to_owned),
    })
}

impl Caller {
    pub(super) async fn objects_in(
        &self,
        place: &Place,
        prefix: &str,
        page: Option<&str>,
        most: u32,
    ) -> Result<Page<Object>, Failure> {
        let what = "list the files of the bucket";
        let mut path = format!(
            "/{}?restype=container&comp=list&maxresults={most}",
            place.container
        );
        for (name, value) in [("prefix", Some(prefix)), ("marker", page)] {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                path.push_str(&format!("&{name}={}", encode(value)));
            }
        }
        let host = place.host();
        let sent = Sent::storage("GET", &host, path, self.clock.now(), what);
        let answer = self.send(sent).await?;
        Ok(read_page(&answer.text()).map_err(|why| unreadable(what, &why))?)
    }

    /// `mark` is the one state of the file that may be deleted. Without it, whatever is there.
    pub(super) async fn drop_object(
        &self,
        place: &Place,
        key: &str,
        mark: Option<String>,
    ) -> Result<(), Failure> {
        let host = place.host();
        let path = path(place, key)?;
        let mut sent = Sent::storage("DELETE", &host, path, self.clock.now(), "delete the file");
        sent.headers.extend(mark.map(|mark| ("if-match", mark)));
        match self.send(sent).await {
            Err(no) if no.is_missing(NO_FILE) => Ok(()),
            other => Ok(other.map(drop)?),
        }
    }

    /// Makes the file of its first `count` pieces. It is not there before this, not even in part.
    ///
    /// The names of the pieces are anyrig's own here, so the marks that other providers give back are only
    /// counted.
    pub(super) async fn join_pieces(
        &self,
        place: &Place,
        key: &str,
        copy: &str,
        count: usize,
    ) -> Result<(), Failure> {
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        if count == 0 {
            let why = "A file in pieces needs at least one";
            return Err(Failure::new(FailureKind::Unsupported, why));
        }
        // The last one is asked for first, so that too many are refused before a long list is made.
        piece(copy, count)?;
        let names: Result<Vec<_>, _> = (1..=count).map(|number| piece(copy, number)).collect();
        self.put_list(place, key, &names?, None).await?;
        Ok(())
    }

    async fn put_list(
        &self,
        place: &Place,
        key: &str,
        names: &[String],
        only: Option<&str>,
    ) -> Result<Answer, Failure> {
        let mut body = "<?xml version=\"1.0\" encoding=\"utf-8\"?><BlockList>".to_owned();
        for name in names {
            // `Latest`, so that the same request still fits after its first answer was lost.
            body.push_str(&format!("<Latest>{name}</Latest>"));
        }
        body.push_str("</BlockList>");
        let host = place.host();
        let path = format!("{}?comp=blocklist", path(place, key)?);
        let what = "put the file together";
        let mut sent = Sent::storage("PUT", &host, path, self.clock.now(), what);
        sent.headers
            .push(("content-type", "application/xml".to_owned()));
        sent.headers
            .extend(only.map(|only| ("if-none-match", only.to_owned())));
        sent.body = body.into_bytes();
        Ok(self.send(sent).await?)
    }

    /// Azure deletes loose pieces after a week, and no request does it alone. Where no file has this name yet,
    /// an empty one takes the pieces away with it. An older file of that name is never touched for that.
    pub(super) async fn forget_pieces(&self, place: &Place, key: &str) -> Result<(), Failure> {
        let host = place.host();
        let what = "show the file";
        let sent = Sent::storage("HEAD", &host, path(place, key)?, self.clock.now(), what);
        let is_there = match self.send(sent).await {
            Ok(_) => true,
            Err(no) if no.is_missing(NO_FILE) => false,
            Err(other) => return Err(other.into()),
        };
        if is_there {
            let why = format!(
                "A file {key:?} is there already, so the pieces of the new one stay. Azure deletes them after a \
                 week, and until then they cost money"
            );
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Copy the file again, which takes their place"));
        }
        let empty = self.put_list(place, key, &[], Some("*")).await?;
        let mark = empty.header("etag").map(str::to_owned);
        let mark = mark.ok_or_else(|| -> Refused { unreadable(what, "it has no mark") })?;
        self.drop_object(place, key, Some(mark)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_read_whole_or_not_at_all() {
        let page = |name: &str| {
            format!(
                "\u{feff}<?xml version=\"1.0\"?><EnumerationResults><Blobs><Blob>{name}<Properties>\
                 <Last-Modified>Thu, 01 Jan 2026 00:00:00 GMT</Last-Modified>\
                 <Content-Length>7</Content-Length></Properties></Blob></Blobs>\
                 <NextMarker>more</NextMarker></EnumerationResults>"
            )
        };
        let read = read_page(&page("<Name>a/b</Name>")).expect("a page");
        assert_eq!(
            (read.items[0].key.as_str(), read.items[0].bytes),
            ("a/b", 7)
        );
        assert!(read.items[0].changed_at.is_some());
        assert_eq!(read.next.as_deref(), Some("more"));
        assert!(read_page(&page("<Name Encoded=\"true\">a%0B</Name>")).is_err());
        assert!(read_page(&page("")).is_err());
    }

    #[test]
    fn the_names_of_all_pieces_have_one_length() {
        let copy = new_copy().expect("random bytes");
        let length = piece(&copy, 1).expect("a name").len();
        assert_eq!(piece(&copy, PIECES).expect("a name").len(), length);
        assert!(piece(&copy, 0).is_err() && piece(&copy, PIECES + 1).is_err());
        assert!(piece("</BlockList>", 1).is_err());
    }
}
