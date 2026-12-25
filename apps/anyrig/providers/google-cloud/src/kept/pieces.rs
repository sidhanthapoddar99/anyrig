//! Copies in pieces, for a file that one link cannot take.

use anyrig_provider_contract::{Failure, FailureKind};
use serde_json::Value;

use crate::{
    call::{Again, Ask, Caller, refused::unreadable, words::encoded},
    kept::{
        bucket::{STORAGE, checked},
        narrow::object_path,
    },
};

/// Google takes no more pieces for one object.
const PIECES: usize = 10_000;

impl Caller {
    pub(crate) async fn begin_pieces(&self, bucket: &str, key: &str) -> Result<String, Failure> {
        let right = "storage.multipartUploads.create";
        let path = format!("/{}/{}?uploads", checked(bucket)?, object_path(key)?);
        let mut ask = Ask::send(
            "POST",
            STORAGE,
            path,
            right,
            &Value::Null,
            Again::WhenTooMany,
        );
        ask.headers = vec![("content-length", "0".to_owned())];
        let said = self.ask(&ask).await?.text();
        let copy = said.split_once("<UploadId>");
        let copy = copy.and_then(|(_, rest)| rest.split_once("</UploadId>"));
        match copy {
            Some((copy, _)) if !copy.is_empty() && !copy.contains(['<', '&']) => {
                Ok(copy.to_owned())
            }
            _ => Err(unreadable(right, "it names no copy").into()),
        }
    }

    pub(crate) async fn finish_pieces(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        let right = "storage.multipartUploads.create";
        let is_mark = |mark: &String| {
            let mark = mark.trim_matches('"');
            !mark.is_empty() && mark.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        if marks.is_empty() || marks.len() > PIECES || !marks.iter().all(is_mark) {
            let why = "The pieces of a copy have no marks that Google could have given";
            return Err(Failure::new(FailureKind::Unsupported, why));
        }
        let parts = (1..).zip(marks).map(|(number, mark): (u32, _)| {
            let mark = mark.trim_matches('"');
            format!("<Part><PartNumber>{number}</PartNumber><ETag>\"{mark}\"</ETag></Part>")
        });
        let body = parts.collect::<String>();
        let path = format!(
            "/{}/{}?uploadId={}",
            checked(bucket)?,
            object_path(key)?,
            encoded(copy)
        );
        let ask = Ask {
            method: "POST",
            headers: vec![
                ("content-type", "application/xml".to_owned()),
                // Never over a file that is there already.
                ("x-goog-if-generation-match", "0".to_owned()),
            ],
            body: format!("<CompleteMultipartUpload>{body}</CompleteMultipartUpload>").into_bytes(),
            again: Again::WhenTooMany,
            ..Ask::get(STORAGE, path, right)
        };
        let said = self.ask(&ask).await?.text();
        // A refusal can come with a good status, because the answer began before the work was done.
        if said.contains("<CompleteMultipartUploadResult") {
            Ok(())
        } else {
            Err(unreadable(right, "it does not say that the file is whole").into())
        }
    }

    pub(crate) async fn drop_pieces(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
    ) -> Result<(), Failure> {
        let right = "storage.multipartUploads.abort";
        let path = format!(
            "/{}/{}?uploadId={}",
            checked(bucket)?,
            object_path(key)?,
            encoded(copy)
        );
        let ask = Ask::send(
            "DELETE",
            STORAGE,
            path,
            right,
            &Value::Null,
            Again::SameTwice,
        );
        match self.ask(&ask).await {
            Ok(_) => Ok(()),
            Err(no) if no.is_missing() => Ok(()),
            Err(no) => Err(no.into()),
        }
    }
}
