//! Adding and removing the table of an own server. Only its own lines change, so the comments, the order and
//! every other byte stay as the person wrote them.

use std::fmt::Write as _;

use anyrig_base::{files, home::Home, lock::Lock};
use anyrig_types::cause::{Cause, Refusal};
use toml_edit::{Document, Item};

use crate::{
    Config, OwnServer,
    edit::{TRIES, end_of_line, put, start_of_line, with_lines},
    error,
    own::is_name,
    text_of,
};

impl Config {
    /// Writes a table `[servers.<name>]` at the end of the file. A name that is there already is refused.
    pub fn add_server(
        home: &Home,
        providers: &[&str],
        name: &str,
        server: &OwnServer,
    ) -> Result<Self, Refusal> {
        if !is_name(name) {
            return Err(Refusal::new(
                Cause::Usage,
                format!("An own server cannot be called {name:?}"),
                "Give it a name of letters, digits, dashes and underscores",
            ));
        }
        change(home, providers, |config, text| {
            if config.servers.contains_key(name) {
                return Err(Refusal::new(
                    Cause::Usage,
                    format!("An own server is called {name} already"),
                    format!(
                        "Choose another name, or take that one out: anyrig server forget {name}"
                    ),
                ));
            }
            let gap = if text.trim().is_empty() { "" } else { "\n" };
            let table = format!("{gap}{}", lines_of(name, server));
            Ok(with_lines(text, text.len(), table.trim_end_matches('\n')))
        })
    }

    /// Takes the table of an own server out of the file. One that is not there is no error, because a removal
    /// that broke off is done again.
    pub fn remove_server(home: &Home, providers: &[&str], name: &str) -> Result<Self, Refusal> {
        change(home, providers, |config, text| {
            if config.servers.contains_key(name) {
                without(text, name).ok_or_else(|| {
                    error(
                        &home.config(),
                        None,
                        &format!("the lines of `servers.{name}` could not be found for a change"),
                        "Remove them by hand, then do this again",
                    )
                })
            } else {
                Ok(text.to_owned())
            }
        })
    }
}

/// Changes the file as a whole or not at all, and reads it back before it is written.
fn change(
    home: &Home,
    providers: &[&str],
    edited: impl Fn(&Config, &str) -> Result<String, Refusal>,
) -> Result<Config, Refusal> {
    let path = home.config();
    let _lock = Lock::wait(&home.lock("config"))?;
    for _ in 0..TRIES {
        let old = text_of(&path)?;
        let text = old.as_deref().unwrap_or_default();
        let before = Config::parse(text, &path, providers)?;
        let new = edited(&before, text)?;
        let config = Config::parse(&new, &path, providers)?;
        if new == text
            || files::replace_private(&path, old.as_deref().map(str::as_bytes), new.as_bytes())?
        {
            return Ok(config);
        }
    }
    Err(error(
        &path,
        None,
        "another program writes it all the time, so nothing was changed",
        "Wait until that program is done, and try again",
    ))
}

fn lines_of(name: &str, server: &OwnServer) -> String {
    let mut text = format!("[servers.{name}]\n");
    let mut line = |key: &str, value: &str| {
        // The writer of the file's own kind knows what has to be escaped.
        let value = toml_edit::Value::from(value);
        let _ = writeln!(text, "{key} = {value}");
    };
    line("ssh", &server.ssh);
    if !server.description.is_empty() {
        line("description", &server.description);
    }
    if let Some(price) = server.usd_per_hour {
        // As text, because a decimal number in the file may lose a digit.
        line("usd_per_hour", price.to_string().trim_start_matches('$'));
    }
    for (key, value) in [
        ("key", &server.key),
        ("via", &server.via),
        ("folder", &server.folder),
        ("tunnel", &server.tunnel),
    ] {
        if let Some(value) = value {
            line(key, value);
        }
    }
    text
}

/// The file without the table of this server. Nothing when it is written in a way that cannot be cut out.
fn without(text: &str, name: &str) -> Option<String> {
    let file = Document::parse(text).ok()?;
    let servers = file.as_table().get("servers")?;
    if let Item::Value(inline) = servers {
        // All of them stand on one line, which holds no comments.
        let mut inline = inline.as_inline_table()?.clone();
        inline.remove(name)?;
        inline.decor_mut().clear();
        return put(text, servers.span()?, &inline.to_string());
    }
    let (key, its) = servers.as_table_like()?.get_key_value(name)?;
    if let Item::Value(value) = its {
        // Such as `homelab = { ssh = "…" }`.
        let lines = start_of_line(text, key.span()?.start)..end_of_line(text, value.span()?.end);
        return put(text, lines, "");
    }
    let table = its.as_table()?;
    let ends = table
        .iter()
        .filter_map(|(_, one)| one.span())
        .map(|at| at.end);
    if table.is_dotted() {
        // Such as `homelab.ssh = "…"`, a line for each value. They need not stand together, so each goes alone.
        let mut lines: Vec<_> = table
            .iter()
            .filter_map(|(name, one)| Some((table.key(name)?.span()?.start, one.span()?.end)))
            .collect();
        if lines.len() != table.len() {
            return None;
        }
        lines.sort_unstable();
        let mut text = text.to_owned();
        for (start, end) in lines.into_iter().rev() {
            text = put(
                &text,
                start_of_line(&text, start)..end_of_line(&text, end),
                "",
            )?;
        }
        return Some(text);
    }
    let head = table.span()?;
    let end = ends.max().unwrap_or(head.end).max(head.end);
    let mut end = end_of_line(text, end);
    // The empty line that parts it from the next one goes along, and a comment behind it stays.
    if text[end..].starts_with('\n') {
        end += 1;
    } else if text[end..].starts_with("\r\n") {
        end += 2;
    }
    let mut start = start_of_line(text, head.start);
    // At the end of the file it is the one before, or each server that came and went would leave a line.
    if text[end..].is_empty() {
        let before = text[..start].strip_suffix('\n').unwrap_or_default();
        if before.ends_with('\n') {
            start = before.len();
        } else if before.ends_with("\n\r") {
            start = before.len() - 1;
        }
    }
    put(text, start..end, "")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const FILE: &str = "# mine\n[caps]\nday = 20 # not more\n\n# the old box\n[servers.old]\nssh = \"me@old\" # attic\n\n# how it looks\n[tui]\nmouse = true\n";

    fn home(text: &str) -> (tempfile::TempDir, Home) {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        files::write_private(&home.config(), text.as_bytes()).expect("written");
        (dir, home)
    }

    #[test]
    fn an_entry_comes_and_goes_and_every_other_byte_stays() {
        let (_dir, home) = home(FILE);
        let server = OwnServer {
            ssh: "sid@homelab:2222".to_owned(),
            description: "it's \"mine\"".to_owned(),
            key: Some("~/.ssh/id_ed25519".to_owned()),
            ..OwnServer::default()
        };
        let config = Config::add_server(&home, &[], "homelab", &server).expect("added");
        assert_eq!(config.servers.get("homelab"), Some(&server));
        let text = fs::read_to_string(home.config()).expect("read");
        assert!(text.starts_with(FILE), "{text}");
        let again = Config::add_server(&home, &[], "homelab", &server).expect_err("there already");
        assert_eq!(again.cause, Cause::Usage);
        Config::remove_server(&home, &[], "homelab").expect("removed");
        Config::remove_server(&home, &[], "homelab").expect("gone already");
        let text = fs::read_to_string(home.config()).expect("read");
        assert_eq!(text, FILE);
        Config::remove_server(&home, &[], "old").expect("removed");
        let text = fs::read_to_string(home.config()).expect("read");
        assert!(
            text.contains("# the old box\n# how it looks\n[tui]"),
            "{text}"
        );
    }
}
