//! The bill and the credits, as AWS's billing answers for them.

use serde_json::{Value, json};

use crate::{
    No, no,
    wire::{Answer, Asked},
};

const SERVER: &str = "anyrig-server";
const KEPT: &str = "anyrig-kept";
/// The record of the one thing that is kept.
pub const KEPT_TAG: &str = "rec_00000000000000000000000001";

/// The filter for all that is without the tag of what is kept.
fn without_kept() -> Value {
    json!({ "Tags": { "Key": KEPT, "MatchOptions": ["ABSENT"] } })
}

/// AWS takes one kind of condition in each part of a filter, and no values beside `ABSENT`.
fn check(filter: &Value) -> Result<(), No> {
    let refused = |why| Err(no(400, "ValidationException", why));
    let Some((name, its)) = filter
        .as_object()
        .filter(|its| its.len() == 1)
        .and_then(|its| its.iter().next())
    else {
        return refused("a part of the filter has not exactly one condition");
    };
    match name.as_str() {
        "And" => its.as_array().into_iter().flatten().try_for_each(check),
        "Not" => check(its),
        "Tags" if its["MatchOptions"] == json!(["ABSENT"]) && its.get("Values").is_some() => {
            refused("a tag that is not there has no values")
        }
        "Tags" | "Dimensions" => Ok(()),
        _ => refused("the filter has an unknown condition"),
    }
}

/// One server of a day over two pages, one thing that is kept, and a tax and a credit. An endless bill always has one
/// more page.
pub(crate) fn cost(asked: &Asked, is_endless: bool, has_kept_tag: bool) -> Result<Answer, No> {
    if asked.action == "ListCostAllocationTags" {
        let keys = asked.json["TagKeys"].as_array().into_iter().flatten();
        let is_on = |key: &&Value| has_kept_tag || **key == SERVER;
        let state = |key| if is_on(&key) { "Active" } else { "Inactive" };
        let tag = |key| json!({ "TagKey": key, "Type": "UserDefined", "Status": state(key) });
        let answer = json!({ "CostAllocationTags": keys.map(tag).collect::<Vec<_>>() });
        return Ok(Answer::text(200, answer.to_string()));
    }
    let filter = &asked.json["Filter"];
    check(filter)?;
    let start = &asked.json["TimePeriod"]["Start"];
    let sum = |first: &str, second: &str, amount: &str| {
        json!({
            "Keys": [first, second],
            "Metrics": { "UnblendedCost": { "Amount": amount, "Unit": "USD" } },
        })
    };
    let is_apart = filter["Dimensions"]["Key"] == "RECORD_TYPE";
    let is_second = asked.json["NextPageToken"] == "2";
    // Summed by the tag of what is kept, everything without that tag would be one large sum for nobody.
    let by_kept = asked.json["GroupBy"][0]["Key"] == KEPT;
    let kept = |tag: &str| {
        vec![
            sum(tag, "XX-EBS:SnapshotUsage", "0.3"),
            sum(tag, "XX-TimedStorage-ByteHrs", "0.02"),
            sum(tag, "XX-DataTransfer-Out-Bytes", "0.05"),
        ]
    };
    let groups = match (is_apart, is_second) {
        _ if by_kept => {
            if filter["And"][1]["Not"] != without_kept() {
                return Err(no(
                    400,
                    "ValidationException",
                    "it also sums what has no such tag",
                ));
            }
            kept(&format!("{KEPT}${KEPT_TAG}"))
        }
        (true, _) => vec![
            sum("Tax", "Amazon Elastic Compute Cloud - Compute", "0.19"),
            sum("Credit", "Amazon Elastic Compute Cloud - Compute", "-0.5"),
        ],
        (false, false) => vec![sum(
            "anyrig-server$",
            "XX-BoxUsage:t3.micro",
            "1.0000000004",
        )],
        (false, true) => {
            let mut all = vec![sum("anyrig-server$", "XX-EBS:VolumeUsage.gp3", "0.25")];
            // Nothing tells what is kept apart unless the question leaves it out.
            if filter["And"][1] != without_kept() {
                all.extend(kept("anyrig-server$"));
            }
            all
        }
    };
    let mut answer = json!({
        "ResultsByTime": [{
            "TimePeriod": { "Start": start, "End": asked.json["TimePeriod"]["End"] },
            "Estimated": true,
            "Groups": groups,
        }],
    });
    if is_endless || !is_apart && !by_kept && !is_second {
        answer["NextPageToken"] = json!("2");
    }
    Ok(Answer::text(200, answer.to_string()))
}

/// One credit that is good for servers, one that is used up, and one that does not say when it ends.
pub(crate) fn credits(asked: &Asked) -> Result<Answer, No> {
    let account = asked.json["accountId"].as_str().unwrap_or_default();
    if account.is_empty() || asked.json["startDate"].as_i64().is_none() {
        return Err(no(
            400,
            "ValidationException",
            "it names no account or no day",
        ));
    }
    let credit = |id: &str, left: &str, end: Value| {
        let usd = |amount: &str| json!({ "currencyAmount": amount, "currencyCode": "USD" });
        json!({
            "creditId": id, "description": "Promotion", "creditType": "Promotion",
            "initialAmount": usd("100"), "remainingAmount": usd(left), "estimatedAmount": usd(left),
            "endDate": end, "applicableProductNames": ["Amazon Elastic Compute Cloud"],
        })
    };
    let all = [
        credit("1", "40.5", json!(4_000_000_000_i64)),
        credit("2", "0", json!(4_000_000_000_i64)),
        credit("3", "7", Value::Null),
    ];
    Ok(Answer::text(200, json!({ "credits": all }).to_string()))
}
