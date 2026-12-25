use anyrig_fake::TYPE;
use serde_json::{Value, json};

/// Every address that changes something or spends money, with what a page would send there.
pub(super) fn all_actions(id: &str) -> Vec<(&'static str, Value)> {
    let form = json!({"server_type": TYPE, "time": "2h", "name": "demo"});
    let end = "2026-01-02T00:00:00Z";
    vec![
        ("/api/start/quote", form.clone()),
        ("/api/start/offers", json!({})),
        (
            "/api/start",
            json!({"key": "k", "form": form, "most": 720_000}),
        ),
        ("/api/extend/quote", json!({"id": id, "time": "1h"})),
        (
            "/api/extend",
            json!({"key": "k", "id": id, "end": end, "most": 9_000_000}),
        ),
        ("/api/end/quote", json!({"ids": [id]})),
        (
            "/api/end",
            json!({"key": "k", "ids": [id], "typed": "first"}),
        ),
        ("/api/jobs/stop", json!({"key": "k"})),
        ("/api/jobs/forget", json!({"key": "k"})),
        ("/api/settings", json!({"key": "caps.day", "value": 900})),
        ("/api/fleets/end", json!({"id": id, "typed": "first"})),
        ("/api/models/end", json!({"id": id, "typed": "first"})),
        ("/api/pools/quote", json!({"name": "ci"})),
        ("/api/pools/on", json!({"seen": {}})),
        ("/api/pools/off", json!({"name": "ci", "typed": "ci"})),
        // These change nothing, but they ask the provider with the person's login.
        ("/api/accounts/check", json!({})),
        ("/api/types", json!({})),
        ("/api/everything", json!({})),
        ("/api/bill", json!({"ask": "again", "agreed": 20_000})),
        ("/api/still-billing", json!({})),
        ("/api/credits/read", json!({"ask": "again"})),
        (
            "/api/credits/add",
            json!({"account": "work", "name": "Mine", "amount": "5", "unit": "", "expires": ""}),
        ),
        ("/api/credits/remove", json!({"id": id})),
        ("/api/report", json!({})),
        ("/api/report/file", json!({})),
        ("/api/background", json!({"asks": true, "all": true})),
        ("/api/background/show", json!({"id": id})),
        ("/api/background/output", json!({"id": id, "errors": false})),
        ("/api/background/stop", json!({"id": id, "typed": "0000"})),
    ]
}
