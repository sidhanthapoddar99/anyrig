//! The services beside EC2: whose keys these are, the place of the images and the price list.

use anyrig_fake::{REGION, TYPE};
use anyrig_provider_contract::Provider;
use serde_json::{Value, json};

use crate::{
    No, State,
    ec2::IMAGE,
    no, ready,
    wire::{Answer, Asked},
};

impl State {
    pub(crate) fn who(&mut self) -> Result<Answer, No> {
        let account = ready(self.fake.account_id())?;
        Ok(Answer::text(
            200,
            format!(
                "<GetCallerIdentityResponse xmlns=\"https://sts.amazonaws.com/doc/2011-06-15/\">\
                 <GetCallerIdentityResult><Arn>arn:aws:iam::{account}:user/x</Arn><UserId>x</UserId>\
                 <Account>{account}</Account></GetCallerIdentityResult></GetCallerIdentityResponse>"
            ),
        ))
    }

    /// The parts add up to the price of the fake: $0.352 for the server, $0.003 for its disk and $0.005 for its
    /// address.
    pub(crate) fn products(&mut self, asked: &Asked) -> Result<Answer, No> {
        let empty = Vec::new();
        let filters = asked.json["Filters"].as_array().unwrap_or(&empty);
        let filter = |name: &str| {
            let filter = filters.iter().find(|filter| filter["Field"] == name);
            filter.and_then(|filter| filter["Value"].as_str())
        };
        let times = match ready(self.fake.offers(REGION))?.first() {
            Some(offer) if offer.price_per_hour > anyrig_fake::PRICE => 2,
            _ => 1,
        };
        let price = |micros: u64| format!("{:.10}", (micros * times) as f64 / 1e6);
        let service = asked.json["ServiceCode"].as_str();
        let all = if filter("regionCode") != Some(REGION) {
            Vec::new()
        } else if filter("volumeApiName") == Some("gp3") {
            vec![
                product("XX-EBS:VolumeUsage.gp3", None, "GB-Mo", &price(67_200)),
                product("XX-EBS:VolumeP-IOPS.gp3", None, "IOPS-Mo", "0.0060000000"),
            ]
        } else if service == Some("AmazonVPC") {
            vec![
                product("XX-PublicIPv4:IdleAddress", None, "Hrs", &price(5_000)),
                product("XX-PublicIPv4:InUseAddress", None, "Hrs", &price(5_000)),
            ]
        } else if filter("operatingSystem") == Some("Linux") && filter("tenancy") == Some("Shared")
        {
            vec![
                product(
                    &format!("XX-BoxUsage:{TYPE}"),
                    Some(TYPE),
                    "Hrs",
                    &price(352_000),
                ),
                product(
                    &format!("XX-Reservation:{TYPE}"),
                    Some(TYPE),
                    "Hrs",
                    "0.0000000000",
                ),
                product(
                    "XX-BoxUsage:t4g.small",
                    Some("t4g.small"),
                    "Hrs",
                    "0.0168000000",
                ),
                product(
                    "XX-BoxUsage:g5.xlarge",
                    Some("g5.xlarge"),
                    "Hrs",
                    "1.0060000000",
                ),
                // One that AWS does not describe.
                product("XX-BoxUsage:x9.new", Some("x9.new"), "Hrs", "0.0010000000"),
                // One with two prices, and one for nothing.
                product("XX-BoxUsage:x1.two", Some("x1.two"), "Hrs", "1.0000000000"),
                product("XX-BoxUsage:x1.two", Some("x1.two"), "Hrs", "2.0000000000"),
                product(
                    "XX-BoxUsage:x1.free",
                    Some("x1.free"),
                    "Hrs",
                    "0.0000000000",
                ),
            ]
        } else {
            return Err(no(
                400,
                "InvalidParameterException",
                "these filters mix prices",
            ));
        };
        let all = match filter("instanceType") {
            Some(name) => all.into_iter().filter(|one| has_type(one, name)).collect(),
            None => all,
        };
        let from: usize = asked.json["NextToken"]
            .as_str()
            .and_then(|from| from.parse().ok())
            .unwrap_or(0);
        let to = (from + self.page).min(all.len());
        let mut answer = json!({ "FormatVersion": "aws_v1", "PriceList": all[from..to] });
        if to < all.len() {
            answer["NextToken"] = json!(to.to_string());
        }
        Ok(Answer::text(200, answer.to_string()))
    }
}

fn has_type(product: &Value, name: &str) -> bool {
    let product = product
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok());
    product.is_some_and(|its| its["product"]["attributes"]["instanceType"] == name)
}

/// An entry of the price list, which is JSON in a text.
fn product(usage: &str, name: Option<&str>, unit: &str, usd: &str) -> Value {
    let product = json!({
        "product": { "attributes": { "usagetype": usage, "instanceType": name }, "sku": "X" },
        "terms": { "OnDemand": { "X.Y": { "priceDimensions": { "X.Y.Z": {
            "unit": unit, "beginRange": "0", "endRange": "Inf", "pricePerUnit": { "USD": usd },
        }}}}},
    });
    json!(product.to_string())
}

pub(crate) fn image(asked: &Asked) -> Result<Answer, No> {
    let name = asked.json["Name"].as_str().unwrap_or_default();
    let is_known = name.starts_with("/aws/service/canonical/ubuntu/server/")
        && name.ends_with("/hvm/ebs-gp3/ami-id")
        && ["/amd64/", "/arm64/"]
            .iter()
            .any(|arch| name.contains(arch));
    if !is_known {
        return Err(no(400, "ParameterNotFound", name));
    }
    let answer = json!({ "Parameter": { "Name": name, "Type": "String", "Value": IMAGE } });
    Ok(Answer::text(200, answer.to_string()))
}
