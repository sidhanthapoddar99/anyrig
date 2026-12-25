//! The look from inside a server whether AWS will take it back. AWS says so two minutes before, as well as it can,
//! and only a place that a server itself reaches knows it.

use std::time::Duration;

use anyrig_provider_contract::NoticeCheck;

/// It needs no login and changes nothing. The first question gets a word that the second one has to bring, because a
/// server of anyrig answers nobody without it. The word goes in through standard input, as every word that opens
/// something.
///
/// It stands in brackets, so that leaving it never ends the shell that runs it. AWS advises to look every 5 seconds.
/// Only a test gives another address.
pub(crate) const CHECK: NoticeCheck = NoticeCheck {
    check: r#"(
place="${ANYRIG_METADATA:-http://169.254.169.254}"
word=$(curl -q -s -f --noproxy '*' --max-time 2 -X PUT \
  -H 'X-aws-ec2-metadata-token-ttl-seconds: 21600' "$place/latest/api/token") || exit 2
[ -n "$word" ] || exit 2
said=$(printf 'header = "X-aws-ec2-metadata-token: %s"\n' "$word" | curl -q -s --noproxy '*' --max-time 2 \
  --config - -w '\n%{http_code}' "$place/latest/meta-data/spot/instance-action") || exit 2
code=$(printf '%s\n' "$said" | tail -n 1)
[ "$code" = 404 ] && exit 1
[ "$code" = 200 ] || exit 2
at=$(printf '%s\n' "$said" | sed -n 's/.*"time"[[:space:]]*:[[:space:]]*"\([0-9TZ:.-]*\)".*/\1/p' | head -n 1)
[ -n "$at" ] || exit 2
printf '%s\n' "$at"
)"#,
    every: Duration::from_secs(5),
};

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        process::Command,
        thread,
    };

    use super::*;

    /// What the check ends with and prints, when the place inside the server answers with this. It is on this
    /// computer.
    fn check(answer: Option<&'static str>) -> (Option<i32>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let place = format!("http://{}", listener.local_addr().expect("its address"));
        thread::spawn(move || {
            // One question for the word, and one that has to bring it.
            for answer in [Some("200 OK\r\n\r\nthe-word"), answer] {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let asked: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
                let has_word = asked.iter().any(|line| line.ends_with(": the-word"));
                let is_first = asked.first().is_some_and(|line| line.starts_with("PUT"));
                let answer = answer.filter(|_| is_first || has_word);
                let _ = answer.map(|answer| {
                    write!(
                        stream,
                        "HTTP/1.1 {}",
                        answer.replacen("\r\n", "\r\nConnection: close\r\n", 1)
                    )
                });
            }
        });
        let output = Command::new("sh")
            .args(["-c", CHECK.check])
            .env("ANYRIG_METADATA", place)
            .output()
            .expect("sh and curl");
        let said = String::from_utf8(output.stdout).expect("text");
        (output.status.code(), said.trim().to_owned())
    }

    #[test]
    fn only_a_clear_no_is_no_notice() {
        let notice =
            "200 OK\r\n\r\n{\"action\": \"terminate\", \"time\": \"2017-09-18T08:22:00Z\"}";
        assert_eq!(
            check(Some(notice)),
            (Some(0), "2017-09-18T08:22:00Z".to_owned())
        );
        assert_eq!(check(Some("404 Not Found\r\n\r\n")).0, Some(1));
        for unclear in [
            None,
            Some("500 Broken\r\n\r\n"),
            Some("401 Unauthorized\r\n\r\n"),
            Some("200 OK\r\n\r\nsomething else"),
        ] {
            assert_eq!(check(unclear), (Some(2), String::new()), "{unclear:?}");
        }
    }
}
