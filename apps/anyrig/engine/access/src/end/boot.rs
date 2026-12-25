//! What a rented server does at its first boot.

use anyrig_provider_contract::Keys;
use anyrig_types::id::RecordId;
use jiff::Timestamp;
use serde_json::{Map, json};

use super::{SCRIPT, moment};

/// The first boot of a server, as a cloud-config. cloud-init puts the keys in place before ssh answers. With
/// `end` it sets the server's timer before that, and turns the server off when that fails.
///
/// `bootcmd` comes before the users and the keys, so a server that somebody can log in to has its end. It runs
/// at each boot, and the script knows a later one by the server's ID.
///
/// With `is_copy` the disk comes from another server, and the keys that opened that one are taken away first.
pub fn boot(server: &RecordId, keys: &Keys, end: Option<Timestamp>, is_copy: bool) -> String {
    let mut all = Map::new();
    if let Some(end) = end {
        let [second, words] = moment(end);
        let command = [
            "sh",
            "-c",
            SCRIPT,
            "anyrig",
            "boot",
            server.as_str(),
            &second,
            &words,
        ];
        all.insert("bootcmd".to_owned(), json!([command]));
    } else if is_copy {
        // With a timer the same command takes the old keys away.
        let command = ["sh", "-c", SCRIPT, "anyrig", "fresh", server.as_str()];
        all.insert("bootcmd".to_owned(), json!([command]));
    }
    all.insert("ssh_deletekeys".to_owned(), json!(true));
    all.insert(
        "ssh_keys".to_owned(),
        json!({ "ed25519_private": keys.host }),
    );
    // No other key opens it, also none that the provider's account would add.
    all.insert("ssh_authorized_keys".to_owned(), json!([keys.login]));
    all.insert("allow_public_ssh_keys".to_owned(), json!(false));
    all.insert("ssh_pwauth".to_owned(), json!(false));
    // Every JSON text is a YAML text too, and it leaves no question about quotes.
    format!("#cloud-config\n{}\n", serde_json::Value::Object(all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_sets_the_end_first_and_holds_no_secret_but_the_first_host_key() {
        let server: RecordId = "rec_00000000000000000000000000".parse().expect("an ID");
        let keys = Keys {
            login: "ssh-ed25519 AAAA anyrig".to_owned(),
            host: "-----BEGIN KEY-----\nsecret\n-----END KEY-----\n".to_owned(),
        };
        let end = "2026-01-01T04:00:00.9Z".parse().expect("a time");
        let read = |text: &str| -> serde_json::Value {
            let text = text
                .strip_prefix("#cloud-config\n")
                .expect("its first line");
            serde_json::from_str(text).expect("JSON")
        };
        let whole = boot(&server, &keys, Some(end), false);
        // A provider takes 16 KiB, and a real key is about 400 letters longer than this one.
        assert!(whole.len() < 15 << 10, "{}", whole.len());
        let with_end = read(&whole);
        let command = with_end["bootcmd"][0].as_array().expect("one command");
        assert_eq!(
            command[3..],
            [
                "anyrig",
                "boot",
                server.as_str(),
                "1767240000",
                "2026-01-01 04:00:00"
            ]
        );
        assert_eq!(with_end["ssh_keys"]["ed25519_private"], keys.host);
        assert_eq!(with_end["ssh_authorized_keys"], json!([keys.login]));
        assert_eq!(with_end.to_string().matches("secret").count(), 1);
        let without = read(&boot(&server, &keys, None, false));
        assert_eq!(without.get("bootcmd"), None);
        assert_eq!(without["ssh_keys"], with_end["ssh_keys"]);
    }
}
