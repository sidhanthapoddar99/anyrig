//! The storage accounts and their containers, which Azure's resource manager answers for.

use anyrig_provider_contract::{Bucket, Failure, FailureKind, Label};
use anyrig_types::money::Usd;
use serde_json::{Value, json};

use super::{Place, bucket, container_for};
use crate::{
    call::Caller,
    group::{TAG, region, tags_of},
    list::{single, usd},
    refused::{Refused, unreadable},
    value::{at, needed, text},
};

const API: &str = "api-version=2023-05-01";
/// The tag by which a person says that anyrig may put its containers into this storage account.
const MARK: &str = "anyrig-buckets";
const NO_CONTAINER: &[&str] = &[
    "ContainerNotFound",
    "ResourceNotFound",
    "ResourceGroupNotFound",
];

impl Caller {
    async fn storage_accounts(&self) -> Result<Vec<Value>, Refused> {
        let path = format!(
            "{}/providers/Microsoft.Storage/storageAccounts?{API}",
            self.subscription()
        );
        self.all(&path, "list the storage accounts").await
    }

    /// The path of a storage account of this subscription. Its group is not in the name of a bucket.
    async fn storage_account(&self, name: &str) -> Result<Value, Failure> {
        let mut all = self.storage_accounts().await?.into_iter();
        let found = all.find(|account| text(account, "name") == Some(name));
        found.ok_or_else(|| {
            let why = format!("This subscription has no storage account {name}");
            Failure::new(FailureKind::NotSetUp, why)
                .with_fix("Look which there are: az storage account list --output table")
        })
    }

    fn containers_path(account: &Value) -> Result<String, Refused> {
        let id = needed(account, "id", "show the storage account")?;
        Ok(format!("{id}/blobServices/default/containers"))
    }

    /// The storage account of this region that a person has marked for anyrig.
    async fn marked_account(&self, place: &str) -> Result<Value, Failure> {
        let place = region(place)?;
        let mut marked: Vec<_> = self
            .storage_accounts()
            .await?
            .into_iter()
            .filter(|account| {
                text(account, "location") == Some(place) && tags_of(account).contains_key(MARK)
            })
            .collect();
        match (marked.pop(), marked.is_empty()) {
            (Some(one), true) => Ok(one),
            (Some(_), false) => Err(Failure::new(
                FailureKind::NotSetUp,
                format!("Several storage accounts in {place} have the tag {MARK}, and one has to be chosen"),
            )
            .with_fix("Leave the tag on one of them")),
            (None, _) => Err(Failure::new(
                FailureKind::NotSetUp,
                format!("No storage account in {place} has the tag {MARK}, and anyrig makes none itself"),
            )
            .with_fix(format!(
                "Make one: az storage account create --name <name> --resource-group <group> --location {place} \
                 --sku Standard_LRS --allow-blob-public-access false --allow-shared-key-access false \
                 --tags {MARK}=yes --subscription {}",
                self.login.subscription
            ))),
        }
    }

    /// Those of every storage account, or of the ones in one region.
    pub(crate) async fn all_buckets(&self, region: Option<&str>) -> Result<Vec<Bucket>, Failure> {
        let what = "list the buckets";
        let mut buckets = Vec::new();
        for account in self.storage_accounts().await? {
            if region.is_some_and(|region| text(&account, "location") != Some(region)) {
                continue;
            }
            let path = format!("{}?{API}", Self::containers_path(&account)?);
            for container in self.all(&path, what).await? {
                buckets.push(bucket(&account, &container)?);
            }
        }
        Ok(buckets)
    }

    pub(super) async fn new_bucket(&self, place: &str, label: &Label) -> Result<Bucket, Failure> {
        let account = self.marked_account(place).await?;
        let what = "make the bucket";
        let path = format!(
            "{}/{}?{API}",
            Self::containers_path(&account)?,
            container_for(&label.tag)
        );
        let body = json!({ "properties": {
            "publicAccess": "None",
            // A name in here takes no `-`.
            "metadata": { TAG.replace('-', "_"): label.tag.as_str() },
        } });
        self.change("PUT", &path, Some(&body), what).await?;
        let made = self.get(&path, what).await?.body;
        let bucket = bucket(&account, &made)?;
        if bucket.is_public != Some(false) {
            let why = "Azure made the bucket and does not show that it is closed to the public";
            return Err(Failure::new(FailureKind::NoAnswer, why));
        }
        Ok(bucket)
    }

    /// The account and the container of a bucket. `None` when Azure says that there is no such container.
    pub(super) async fn container(&self, place: &Place) -> Result<Option<(Value, Value)>, Failure> {
        let account = self.storage_account(&place.account).await?;
        let path = format!(
            "{}/{}?{API}",
            Self::containers_path(&account)?,
            place.container
        );
        match self.get(&path, "show the bucket").await {
            Ok(said) => Ok(Some((account, said.body))),
            Err(no) if no.is_missing(NO_CONTAINER) => Ok(None),
            Err(other) => Err(other.into()),
        }
    }

    pub(super) async fn drop_bucket(&self, place: &Place) -> Result<(), Failure> {
        let Some((account, _)) = self.container(place).await? else {
            return Ok(());
        };
        let first = self.objects_in(place, "", None, 1).await?;
        if !first.items.is_empty() || first.next.is_some() {
            let why = format!(
                "The bucket {} still holds files, so it is not deleted",
                place.text()
            );
            return Err(
                Failure::new(FailureKind::Unsupported, why).with_fix("Delete its files first")
            );
        }
        let path = format!(
            "{}/{}?{API}",
            Self::containers_path(&account)?,
            place.container
        );
        match self
            .change("DELETE", &path, None, "delete the bucket")
            .await
        {
            Err(no) if no.is_missing(NO_CONTAINER) => Ok(()),
            other => Ok(other.map(drop)?),
        }
    }

    /// Adds one rule to the account's policy that deletes by age. Azure keeps one policy for a whole account,
    /// and a change replaces it, so every rule that somebody else made is sent back as it was.
    pub(super) async fn add_rule(
        &self,
        place: &Place,
        prefix: &str,
        days: u32,
    ) -> Result<(), Failure> {
        let what = "let old files be deleted";
        let account = self.storage_account(&place.account).await?;
        let id = needed(&account, "id", what)?;
        let path = format!("{id}/managementPolicies/default?{API}");
        let old = match self.get(&path, what).await {
            Ok(said) => said.body,
            Err(no) if no.is_missing(&["ManagementPolicyNotFound", "ResourceNotFound"]) => {
                json!({})
            }
            Err(other) => return Err(other.into()),
        };
        let mut rules = match at(&old, "properties/policy/rules") {
            Some(Value::Array(rules)) => rules.clone(),
            None => Vec::new(),
            Some(_) => return Err(unreadable(what, "its rules are no list").into()),
        };
        let below = format!("{}/{prefix}", place.container);
        let name = format!("anyrig{}", super::sign::short_name(&below));
        rules.retain(|rule| text(rule, "name") != Some(&name));
        rules.push(json!({
            "enabled": true,
            "name": name,
            "type": "Lifecycle",
            "definition": {
                "filters": { "blobTypes": ["blockBlob"], "prefixMatch": [below] },
                "actions": { "baseBlob": { "delete": { "daysAfterModificationGreaterThan": days } } },
            },
        }));
        let body = json!({ "properties": { "policy": { "rules": rules } } });
        self.change("PUT", &path, Some(&body), what).await?;
        Ok(())
    }

    /// The first step of the price for a GiB and a month, in the kind of storage account that anyrig uses in
    /// this region: `Hot LRS`, unless the marked account is of another kind.
    pub(crate) async fn bucket_month(&self, place: &str) -> Result<Usd, Refused> {
        let place = region(place)?;
        let account = self.marked_account(place).await.ok();
        let of = |path: &str| account.as_ref().and_then(|account| text(account, path));
        let tier = of("properties/accessTier").unwrap_or("Hot");
        let copies = of("sku/name")
            .and_then(|sku| sku.split('_').nth(1))
            .unwrap_or("LRS");
        let meter = format!("{tier} {copies} Data Stored");
        let filter = format!(
            "serviceName eq 'Storage' and armRegionName eq '{place}' and priceType eq 'Consumption' and \
             productName eq 'General Block Blob v2' and meterName eq '{meter}'"
        );
        let lines = self.lines(&filter).await?;
        let now = self.clock.now();
        let price = lines.iter().filter(|line| line.meter() == meter);
        let price = single(price.filter_map(|line| line.first_price("1 GB/Month", now)));
        let price = price.and_then(|price| usd(price.into()));
        price.ok_or_else(|| unreadable("show the price of a bucket", "its list has not one for it"))
    }
}
