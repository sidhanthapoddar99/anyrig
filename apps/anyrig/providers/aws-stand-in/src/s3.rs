//! Buckets and what is in them, as S3 answers for them.

use std::collections::BTreeMap;

use crate::{
    No, no,
    wire::{Answer, Asked},
};

#[derive(Default)]
struct Bucket {
    /// The tags of its start, as they came.
    tags: String,
    locks: String,
    life: String,
    files: Vec<String>,
}

#[derive(Default)]
pub(crate) struct All {
    buckets: BTreeMap<String, Bucket>,
    /// The locks are not shown as closed, whatever was asked for.
    pub(crate) opens: bool,
    /// A new rule is taken, and only the old ones are shown.
    pub(crate) has_old_rules: bool,
}

/// What a request does, by the name of the right for it.
pub(crate) fn action(
    service: &str,
    method: &str,
    path: &str,
    fields: &[(String, String)],
) -> Option<&'static str> {
    let has = |name: &str| fields.iter().any(|(key, _)| key == name);
    Some(match (method, path == "/") {
        ("GET", true) if service == "s3" => "ListAllMyBuckets",
        ("GET", true) if has("publicAccessBlock") => "GetBucketPublicAccessBlock",
        ("PUT", true) if has("publicAccessBlock") => "PutBucketPublicAccessBlock",
        ("GET", true) if has("lifecycle") => "GetLifecycleConfiguration",
        ("PUT", true) if has("lifecycle") => "PutLifecycleConfiguration",
        ("GET", true) if has("tagging") => "GetBucketTagging",
        ("GET", true) if has("uploads") => "ListBucketMultipartUploads",
        ("GET", true) if has("list-type") => "ListBucket",
        ("PUT", true) if fields.is_empty() => "CreateBucket",
        ("DELETE", true) => "DeleteBucket",
        ("DELETE", false) if has("uploadId") => "AbortMultipartUpload",
        ("DELETE", false) => "DeleteObject",
        ("POST" | "PUT", false) => "PutObject",
        _ => return None,
    })
}

impl All {
    pub(crate) fn names(&self) -> Vec<String> {
        self.buckets.keys().cloned().collect()
    }

    /// The rules by which files go by themselves, as they came. Empty when nobody wrote any.
    pub(crate) fn rules(&mut self, bucket: &str) -> &mut String {
        &mut self.buckets.get_mut(bucket).expect("such a bucket").life
    }

    pub(crate) fn put(&mut self, bucket: &str, key: &str) {
        let bucket = self.buckets.get_mut(bucket).expect("such a bucket");
        bucket.files.push(key.to_owned());
    }

    pub(crate) fn answer(&mut self, asked: &Asked) -> Result<Answer, No> {
        let text = |body: String| Ok(Answer::text(200, body));
        if asked.action == "ListAllMyBuckets" {
            let one = |name: &String| {
                format!(
                    "<Bucket><Name>{name}</Name><CreationDate>2026-01-01T00:00:00.000Z</CreationDate></Bucket>"
                )
            };
            let region = asked.field("bucket-region");
            let here = |name: &&String| region.is_none_or(|region| name.contains(region));
            let all: String = self.buckets.keys().filter(here).map(one).collect();
            return text(format!(
                "<ListAllMyBucketsResult><Buckets>{all}</Buckets></ListAllMyBucketsResult>"
            ));
        }
        let name = asked.service.trim_end_matches(".s3");
        if asked.action == "CreateBucket" {
            if self.buckets.contains_key(name) {
                return Err(no(409, "BucketAlreadyOwnedByYou", "it is there"));
            }
            let tags = asked.body.split_once("<Tags>");
            let tags = tags.and_then(|(_, rest)| rest.split_once("</Tags>"));
            let bucket = Bucket {
                tags: tags.map(|(tags, _)| tags.to_owned()).unwrap_or_default(),
                ..Bucket::default()
            };
            self.buckets.insert(name.to_owned(), bucket);
            return text(String::new());
        }
        let (opens, has_old_rules) = (self.opens, self.has_old_rules);
        let Some(bucket) = self.buckets.get_mut(name) else {
            return Err(no(404, "NoSuchBucket", "there is none"));
        };
        match asked.action.as_str() {
            "PutBucketPublicAccessBlock" => {
                bucket.locks.clone_from(&asked.body);
                if opens {
                    bucket.locks = bucket.locks.replacen("true", "false", 1);
                }
                text(String::new())
            }
            "GetBucketPublicAccessBlock" if bucket.locks.is_empty() => {
                let code = "NoSuchPublicAccessBlockConfiguration";
                Err(no(404, code, "there is none"))
            }
            "GetBucketPublicAccessBlock" => text(bucket.locks.clone()),
            "PutLifecycleConfiguration" => {
                if !has_old_rules {
                    bucket.life.clone_from(&asked.body);
                }
                text(String::new())
            }
            "GetLifecycleConfiguration" if bucket.life.is_empty() => {
                Err(no(404, "NoSuchLifecycleConfiguration", "there is none"))
            }
            "GetLifecycleConfiguration" => text(bucket.life.clone()),
            "GetBucketTagging" => text(format!(
                "<Tagging><TagSet>{}</TagSet></Tagging>",
                bucket.tags
            )),
            "ListBucketMultipartUploads" => {
                text("<ListMultipartUploadsResult></ListMultipartUploadsResult>".to_owned())
            }
            "ListBucket" => {
                let file =
                    |key: &String| format!("<Contents><Key>{key}</Key><Size>7</Size></Contents>");
                let files: String = bucket.files.iter().map(file).collect();
                text(format!(
                    "<ListBucketResult><IsTruncated>false</IsTruncated>{files}</ListBucketResult>"
                ))
            }
            "PutObject" if asked.field("uploads").is_some() => text(
                "<InitiateMultipartUploadResult><UploadId>copy-1</UploadId></InitiateMultipartUploadResult>"
                    .to_owned(),
            ),
            "DeleteObject" => {
                bucket.files.retain(|key| *key != asked.path);
                Ok(Answer::text(204, String::new()))
            }
            "DeleteBucket" if !bucket.files.is_empty() => {
                Err(no(409, "BucketNotEmpty", "something is in it"))
            }
            "DeleteBucket" => {
                self.buckets.remove(name);
                Ok(Answer::text(204, String::new()))
            }
            other => Err(no(501, "NotImplemented", other)),
        }
    }
}
