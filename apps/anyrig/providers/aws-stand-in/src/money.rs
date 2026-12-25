//! The bill and the credits, as AWS's billing answers for them.

use serde_json::{Value, json};

use crate::{
    No, no,
    wire::{Answer, Asked},
};

/// One server of a day, over two pages, and a tax and a credit on one. An endless bill always has one more page.
pub(crate) fn cost(asked: &Asked, is_endless: bool) -> Result<Answer, No> {
    if asked.action == "ListCostAllocationTags" {
        let tag = json!({ "TagKey": "anyrig-server", "Type": "UserDefined", "Status": "Active" });
        let answer = json!({ "CostAllocationTags": [tag] });
        return Ok(Answer::text(200, answer.to_string()));
    }
    let start = &asked.json["TimePeriod"]["Start"];
    let sum = |first: &str, second: &str, amount: &str| {
        json!({
            "Keys": [first, second],
            "Metrics": { "UnblendedCost": { "Amount": amount, "Unit": "USD" } },
        })
    };
    let is_apart = asked.json["Filter"]["Dimensions"]["Key"] == "RECORD_TYPE";
    let is_second = asked.json["NextPageToken"] == "2";
    let groups = match (is_apart, is_second) {
        (true, _) => vec![
            sum("Tax", "Amazon Elastic Compute Cloud - Compute", "0.19"),
            sum("Credit", "Amazon Elastic Compute Cloud - Compute", "-0.5"),
        ],
        (false, false) => vec![sum(
            "anyrig-server$",
            "XX-BoxUsage:t3.micro",
            "1.0000000004",
        )],
        (false, true) => vec![sum("anyrig-server$", "XX-EBS:VolumeUsage.gp3", "0.25")],
    };
    let mut answer = json!({
        "ResultsByTime": [{
            "TimePeriod": { "Start": start, "End": asked.json["TimePeriod"]["End"] },
            "Estimated": true,
            "Groups": groups,
        }],
    });
    if is_endless || !is_apart && !is_second {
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
