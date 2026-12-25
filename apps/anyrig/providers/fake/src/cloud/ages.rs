//! The rules by which the fake cloud deletes files by their age. It keeps them as they are asked for, and time does the
//! rest.

use anyrig_provider_contract::{AgeRule, Failure, Sooner};
use anyrig_types::kept::DAY;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::Cloud;

/// One rule, with the name that a person gave it. One without a name is anyrig's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Age {
    pub(crate) prefix: String,
    pub(crate) days: u32,
    pub(crate) name: Option<String>,
}

impl Cloud {
    /// Any rule of anyrig's that is there goes, as at a real provider.
    pub(crate) fn delete_after(
        &mut self,
        bucket: &str,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        let ages = &mut self.stored_mut(bucket)?.ages;
        ages.retain(|one| one.name.is_some());
        let sooner = ages
            .iter()
            .filter_map(|its| {
                Sooner::than(
                    (prefix, days),
                    its.name.as_deref(),
                    &its.prefix,
                    Some(its.days),
                )
            })
            .collect();
        ages.push(Age {
            prefix: prefix.to_owned(),
            days,
            name: None,
        });
        Ok(AgeRule {
            is_shown: true,
            sooner,
        })
    }

    pub(crate) fn add_age(&mut self, bucket: &str, age: Age) {
        let bucket = self.stored_mut(bucket).expect("the bucket is there");
        bucket.ages.push(age);
    }

    /// Each rule, as its prefix and its days.
    pub(crate) fn ages(&mut self, bucket: &str) -> Vec<(String, u32)> {
        let bucket = self.stored_mut(bucket).expect("the bucket is there");
        let ages = bucket.ages.iter();
        ages.map(|its| (its.prefix.clone(), its.days)).collect()
    }

    /// Deletes what is old enough by now.
    pub(crate) fn age_files(&mut self) {
        let now = self.now;
        for bucket in &mut self.stored {
            let ages = std::mem::take(&mut bucket.ages);
            let is_old = |changed_at: Timestamp, days: u32| {
                let days = i32::try_from(days).unwrap_or(i32::MAX);
                now.duration_since(changed_at) >= DAY * days
            };
            if !ages.is_empty() {
                bucket.weigh(now);
                bucket.files.retain(|file| {
                    let goes = |one: &Age| {
                        file.key.starts_with(&one.prefix) && is_old(file.changed_at, one.days)
                    };
                    !ages.iter().any(goes)
                });
            }
            bucket.ages = ages;
        }
    }
}
