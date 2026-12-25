//! What is in a bucket: listing it, deleting one object, and copies that come in pieces.

use anyrig_http::Answer;
use anyrig_provider_contract::{Failure, FailureKind, Object, Page};

use super::{Name, SAFE, read};
use crate::{
    call::{Again, Caller},
    refused::{Refused, nothing_made, refused, unreadable},
    request, xml,
};

const PAGES: usize = 1000;

/// The path of an object. Without a key a request would be for the whole bucket, and one that deletes would delete it.
pub(super) fn path(key: &str) -> Result<String, Failure> {
    if key.is_empty() || key.len() > 1024 {
        let why = format!("{key:?} cannot be the name of a file in a bucket");
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    Ok(request::path(key))
}

impl Caller {
    /// The keys come encoded, because a key may hold letters that XML cannot.
    pub(super) async fn objects(
        &self,
        name: Name<'_>,
        prefix: &str,
        page: Option<&str>,
        most: u32,
    ) -> Result<Page<Object>, Refused> {
        let right = "s3:ListBucket";
        let mut call = name.call("GET", right);
        call.query = vec![
            ("list-type", "2".to_owned()),
            ("encoding-type", "url".to_owned()),
            ("max-keys", most.to_string()),
            ("prefix", prefix.to_owned()),
        ];
        let token = page.map(|page| ("continuation-token", page.to_owned()));
        call.query.extend(token);
        let answer = self.send(&call).await?;
        read(&answer, right, "ListBucketResult", |root| {
            let mut items = Vec::new();
            for one in xml::each(root, "Contents") {
                let (key, size) = (xml::needed(one, "Key")?, xml::needed(one, "Size")?);
                let changed_at = xml::text(one, "LastModified");
                items.push(Object {
                    key: plain(key).ok_or_else(|| format!("its key {key:?} is broken"))?,
                    bytes: size.parse().map_err(|_| format!("its Size is {size}"))?,
                    changed_at: changed_at.and_then(|time| time.parse().ok()),
                });
            }
            let next = xml::text(root, "NextContinuationToken").map(str::to_owned);
            if xml::flag(root, "IsTruncated")? != next.is_some() {
                return Err("it does not say whether there is more".to_owned());
            }
            Ok(Page { items, next })
        })
    }

    /// In a bucket that keeps old versions this deletes nothing, and the file goes on billing. anyrig makes no such
    /// bucket, so somebody changed it.
    pub(super) async fn delete_object(&self, name: Name<'_>, key: &str) -> Result<(), Failure> {
        let mut call = name.call("DELETE", "s3:DeleteObject");
        call.path = path(key)?;
        call.good = &[200, 204];
        let answer = self.send(&call).await?;
        if answer.header("x-amz-version-id").is_some() {
            let why = format!(
                "The bucket {} keeps old versions, so {key:?} is still there and costs money",
                name.whole
            );
            return Err(Failure::new(FailureKind::NotSetUp, why)
                .with_fix("Delete all versions of it in AWS's console"));
        }
        Ok(())
    }

    /// Asked once: a second try would begin a second copy. One that nobody finishes goes after a day by itself, and the
    /// rule for that is there before the first piece.
    pub(super) async fn begin_pieces(&self, name: Name<'_>, key: &str) -> Result<String, Refused> {
        let right = "s3:PutObject";
        let mut call = name.call("POST", right);
        call.path = path(key)?;
        self.end_unfinished(name).await.map_err(nothing_made)?;
        call.query = vec![("uploads", String::new())];
        call.again = Again::WhenTooMany;
        let answer = self.send(&call).await?;
        read(&answer, right, "InitiateMultipartUploadResult", |root| {
            xml::needed(root, "UploadId").map(str::to_owned)
        })
    }

    /// S3 can say 200 and put an error into the answer, so only the answer itself counts.
    pub(super) async fn finish_pieces(
        &self,
        name: Name<'_>,
        key: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        let right = "s3:PutObject";
        if marks.is_empty() {
            let why = "A copy without a piece cannot be finished";
            return Err(Failure::new(FailureKind::Unsupported, why));
        }
        let mut document =
            "<CompleteMultipartUpload xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">"
                .to_owned();
        for (number, mark) in (1..).zip(marks) {
            document.push_str(&format!(
                "<Part><PartNumber>{number}</PartNumber><ETag>{}</ETag></Part>",
                xml::escaped(mark.trim())
            ));
        }
        document.push_str("</CompleteMultipartUpload>");
        let mut call = name.call("POST", right);
        call.path = path(key)?;
        call.query = vec![("uploadId", copy.to_owned())];
        call.headers = vec![
            ("content-type", "application/xml".to_owned()),
            ("if-none-match", "*".to_owned()),
        ];
        call.body = document.into_bytes();
        call.again = Again::WhenTooMany;
        let answer = self.send(&call).await?;
        let done = "CompleteMultipartUploadResult";
        let said = read(&answer, right, done, |root| {
            xml::needed(root, "ETag").map(drop)
        });
        said.map_err(|unclear| {
            // An error inside a good answer has a code of its own. As a 500 it is never taken for a clear no.
            let as_error = refused(
                right,
                &Answer {
                    status: 500,
                    ..answer
                },
            );
            if as_error.code.is_empty() {
                unclear.failure
            } else {
                as_error.failure
            }
        })
    }

    pub(super) async fn drop_pieces(
        &self,
        name: Name<'_>,
        key: &str,
        copy: &str,
    ) -> Result<(), Refused> {
        let mut call = name.call("DELETE", "s3:AbortMultipartUpload");
        call.path = path(key)?;
        call.query = vec![("uploadId", copy.to_owned())];
        call.good = &[200, 204];
        call.again = SAFE;
        match self.send(&call).await {
            Err(no) if no.code != "NoSuchUpload" => Err(no),
            _ => Ok(()),
        }
    }

    /// The pieces of every copy that nobody finished.
    pub(super) async fn drop_all_pieces(&self, name: Name<'_>) -> Result<(), Refused> {
        let right = "s3:ListBucketMultipartUploads";
        for _ in 0..PAGES {
            let mut call = name.call("GET", right);
            call.query = vec![
                ("uploads", String::new()),
                ("encoding-type", "url".to_owned()),
            ];
            let answer = self.send(&call).await?;
            let copies = read(&answer, right, "ListMultipartUploadsResult", |root| {
                let copy = |one| {
                    let key = xml::needed(one, "Key")?;
                    let key = plain(key).ok_or_else(|| format!("its key {key:?} is broken"))?;
                    Ok((key, xml::needed(one, "UploadId")?.to_owned()))
                };
                let copies = xml::each(root, "Upload").map(copy);
                copies.collect::<Result<Vec<_>, _>>()
            })?;
            // What was dropped is not in the next list, so the first page is always the right one.
            if copies.is_empty() {
                return Ok(());
            }
            for (key, copy) in copies {
                self.drop_pieces(name, &key, &copy).await?;
            }
        }
        Err(unreadable(right, "it never ends"))
    }
}

/// A key as it was before S3 encoded it. A space comes as `+`.
fn plain(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut all = Vec::new();
    while let Some(byte) = bytes.next() {
        all.push(match byte {
            b'+' => b' ',
            b'%' => {
                let digit = |byte: Option<u8>| char::from(byte?).to_digit(16);
                let (high, low) = (digit(bytes.next())?, digit(bytes.next())?);
                u8::try_from(high * 16 + low).ok()?
            }
            other => other,
        });
    }
    String::from_utf8(all).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_for_a_file_is_never_one_for_the_bucket() {
        assert!(path("").is_err());
        assert_eq!(path("a/b c").as_deref(), Ok("/a/b%20c"));
    }

    #[test]
    fn a_key_comes_back_as_it_was_or_not_at_all() {
        assert_eq!(plain("a+b%2Bc%C3%BC/d").as_deref(), Some("a b+cü/d"));
        for broken in ["%", "%2", "%zz", "%ff"] {
            assert_eq!(plain(broken), None, "{broken}");
        }
    }
}
