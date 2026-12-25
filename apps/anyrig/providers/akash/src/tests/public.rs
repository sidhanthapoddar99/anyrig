//! What the Console answers everybody: the blocks, the prices and who would bid.

use jiff::SignedDuration;
use serde_json::{Value, json};

use super::{
    console::{BLOCK_MILLIS, FIRST_BLOCK, World},
    wire::Asked,
};

impl World {
    pub(super) fn public(&self, asked: &Asked) -> Option<(u16, Value)> {
        let now = self.hands.read();
        if let Some(height) = asked.path.strip_prefix("/v1/blocks/") {
            let height: i64 = height.parse().ok()?;
            if height > self.height(self.read_in()) {
                let why = json!({ "message": "Block not found", "code": "not_found" });
                return Some((404, why));
            }
            let millis = (height - FIRST_BLOCK) * BLOCK_MILLIS;
            let time = self.start + SignedDuration::from_millis(millis);
            let block = json!({ "height": height, "datetime": time.to_string() });
            return Some((200, block));
        }
        let said = match asked.path.as_str() {
            "/v1/blockchain-status" => json!({ "latestBlockHeight": self.height(now) }),
            "/v1/deployment-funding-config" => json!({ "data": {
                "targetRunwayHours": 48, "balanceHeadroomUsd": 5, "defaultDepositUsd": 0.5,
            } }),
            "/v1/placement-options" => json!({
                "regions": ["eu-west"], "regionProviderCounts": { "eu-west": 2 }, "gpus": [],
            }),
            "/v1/gpu-prices" => json!({ "models": [] }),
            "/v1/pricing" => {
                let price = |spec: &Value| json!({ "spec": spec, "akash": 10.0 });
                asked.body.as_array()?.iter().map(price).collect()
            }
            "/v1/bid-screening" => {
                json!({ "providers": [{ "isAudited": true, "availableGpus": 0 }] })
            }
            _ => return None,
        };
        Some((200, said))
    }
}
