//! The part of the script that looks at the server while the command runs.
//!
//! It is plain shell and reads what the kernel counts under `/proc` and `/sys`. Nothing is installed there and no
//! file is left. It speaks over the marks of the command, so it needs no connection of its own.
//!
//! What it costs, measured over ten minutes on a computer with 32 cores and one GPU that other work kept half busy:
//! 600 samples and none missing, 2.1 seconds of one core's time in all, which is a third of a percent of one core.
//! Its shells hold 6 MB of memory together, and the program that asks the GPU 30 MB. The samples took 60 kB of the
//! database.

/// What marks the programs that it starts, because they are none of the command's.
pub(crate) const VARIABLE: &str = "ANYRIG_SAMPLER";

/// Stands before the command, behind [`SHELL`](crate::counters::SHELL), whose functions it calls. Everything that it
/// starts runs beside the command, and never holds up its end.
///
/// - `e` ends what was started, and looks first whether that is still its own.
/// - The loop sleeps to the next whole second of the server's own clock, so that it never falls behind. A server
///   whose `sleep` knows only whole seconds drifts a little.
/// - Nothing here catches a signal, because the shells differ in when they notice one.
/// - All of it ends within a second when the script is gone or when nobody listens any more.
pub(crate) const BEGIN: &str = r#"e() { for x in "$@"; do read -r v v v k v <"/proc/$x/stat" && [ "$k" = $$ ] && kill "$x"; done; }
S= G=
if [ -r "$proc/uptime" ]; then
  p; r s
  (
    l=; ANYRIG_SAMPLER=1 sleep 0.01 || l=1
    while :; do
      w=${u#*.}; w=${w#0}; w=$((100-w))
      case $w in 100) w=1;; ?) w=0.0$w;; *) w=0.$w;; esac
      ANYRIG_SAMPLER=1 sleep ${l:-$w} 3>&- || exit
      kill -0 $$ && r s || exit
    done
  ) </dev/null >/dev/null & S=$!
  if i; then
    ANYRIG_SAMPLER=1 nvidia-smi $Q -l 1 </dev/null 3>&- |
      while read -r x && kill -0 $$; do m "g $x"; done >/dev/null & G=$!
  fi
fi
"#;

/// Stands behind the command, once its code is safe. The last reading is for what came after the last second.
pub(crate) const END: &str = "[ -z \"$S\" ] || { e $S $G; (r e); }; ";

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::{
        fs,
        io::Read,
        os::unix::{fs::PermissionsExt, process::CommandExt},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use anyrig_base::random;
    use anyrig_types::id::RecordId;

    use crate::marks::{Marks, Part};

    /// Finds everything that one of these scripts started.
    const TRIAL: &str = "ANYRIG_TRIAL";
    /// A program that answers like that of NVIDIA, for two GPUs.
    const GPUS: &str =
        "#!/bin/sh\nwhile echo '0, 50, 1000, 8000' && echo '1, 70, 3000, 8000'; do sleep 1; done\n";

    /// A folder with a server's GPUs in it. Another program writes the file, because Linux starts none that this
    /// one still holds open, and each test that starts something beside this one would hold it for a moment.
    fn with_gpus() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a folder");
        let text = dir.path().join("text");
        fs::write(&text, GPUS).expect("written");
        fs::set_permissions(&text, fs::Permissions::from_mode(0o700)).expect("set");
        let mut copy = Command::new("cp");
        let copy = copy.arg(&text).arg(dir.path().join("nvidia-smi"));
        assert!(copy.status().expect("cp starts").success());
        dir
    }

    /// The script as it runs on a server, in this shell, with this program behind it.
    fn begins(shell: &[&str], folder: &Path, trial: &str, command: &str) -> Child {
        // No other test on this computer has this run, because one of them ends all that belongs to its own.
        let id = RecordId::from_parts(1, random::bytes().expect("random bytes"));
        let words = ["sh", "-c", command].map(Into::into);
        let script = crate::script::plain("5ec", &id, &words);
        let path = format!("{}:/usr/bin:/bin", folder.display());
        let mut child = Command::new(shell[0]);
        child.args(&shell[1..]).arg("-c").arg(script);
        child.env("PATH", path).env(TRIAL, trial).process_group(0);
        child
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        child.spawn().expect("the shell starts")
    }

    /// The marks of the script, until nobody can write any more of them. It takes `held` away once these are enough, and
    /// that ends the command.
    fn marks(child: &mut Child, held: &Path, enough: impl Fn(&[String]) -> bool) -> Vec<String> {
        let errors = child.stderr.as_mut().expect("a pipe");
        let (mut reader, mut all) = (Marks::new("5ec"), Vec::new());
        let mut piece = [0; 4096];
        loop {
            if held.exists() && enough(&all) {
                fs::remove_file(held).expect("removed");
            }
            let size = errors.read(&mut piece).expect("read");
            if size == 0 {
                return all;
            }
            all.extend(
                reader
                    .take(&piece[..size])
                    .into_iter()
                    .map(|part| match part {
                        Part::Mark(word) => word,
                        Part::Text(text) => {
                            panic!("{:?} is no mark", String::from_utf8_lossy(&text))
                        }
                    }),
            );
        }
    }

    fn count(marks: &[String], kind: &str) -> usize {
        marks.iter().filter(|mark| mark.starts_with(kind)).count()
    }

    /// A file for one command, which goes on for as long as it is there. A folder that is gone has none, so nothing goes
    /// on after a test.
    fn held(folder: &Path, trial: &str) -> (PathBuf, String) {
        let held = folder.join(trial);
        fs::write(&held, "").expect("written");
        let waits = format!("while [ -e '{}' ]; do sleep 0.1; done", held.display());
        (held, waits)
    }

    /// What is left of it.
    fn left(trial: &str) -> Vec<String> {
        let word = format!("{TRIAL}={trial}\0");
        let all = fs::read_dir("/proc").expect("read").flatten();
        let its = all.filter(|one| {
            let environ = fs::read(one.path().join("environ")).unwrap_or_default();
            String::from_utf8_lossy(&environ).contains(&word)
        });
        its.map(|one| fs::read_to_string(one.path().join("cmdline")).unwrap_or_default())
            .collect()
    }

    fn goes_away(trial: &str) {
        until(trial, <[String]>::is_empty);
    }

    /// Waits until this is so for what is left of it.
    fn until(trial: &str, is_so: impl Fn(&[String]) -> bool) {
        let begun = Instant::now();
        loop {
            let left = left(trial);
            if is_so(&left) {
                return;
            }
            assert!(begun.elapsed() < Duration::from_secs(60), "{left:?}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The shells that a server may have as its plain one.
    fn shells() -> Vec<Vec<&'static str>> {
        let all = [
            vec!["sh"],
            vec!["dash"],
            vec!["bash", "--posix"],
            vec!["busybox", "sh"],
        ];
        let is_here = |shell: &Vec<&str>| {
            let mut tried = Command::new(shell[0]);
            let tried = tried.args(&shell[1..]).args(["-c", "exit 0"]).output();
            tried.is_ok_and(|done| done.status.success())
        };
        all.into_iter().filter(is_here).collect()
    }

    #[test]
    fn every_plain_shell_sends_readings_until_the_command_ends_and_leaves_nothing() {
        let dir = with_gpus();
        thread::scope(|scope| {
            for (number, shell) in shells().into_iter().enumerate() {
                let folder = dir.path();
                scope.spawn(move || {
                    let trial = format!("ends-{}-{number}", std::process::id());
                    // It cannot see how it is watched, and what it leaves behind is not waited for.
                    let (held, waits) = held(folder, &trial);
                    let command = format!(
                        "[ -z \"$ANYRIG_SAMPLER$S$G$D$N$B$C$Q\" ] || exit 8; {waits}; exit 7"
                    );
                    let mut child = begins(&shell, folder, &trial, &command);
                    // They come one after another while the command runs: one at the beginning and one at each whole
                    // second, and those of both GPUs.
                    let marks = marks(&mut child, &held, |marks| {
                        count(marks, "s ") >= 3
                            && count(marks, "g 0, 50, ") >= 2
                            && count(marks, "g 1, 70, ") >= 2
                    });
                    assert!(!held.exists(), "{shell:?}: {marks:?}");
                    assert_eq!(child.wait().expect("ended").code(), Some(7), "{shell:?}");
                    assert_eq!(count(&marks, "h "), 1, "{shell:?}: {marks:?}");
                    assert_eq!(count(&marks, "e "), 1, "{shell:?}: {marks:?}");
                    assert_eq!(marks.last().map(String::as_str), Some("code 7"));
                    for mark in &marks[..marks.len() - 1] {
                        assert!(
                            crate::counters::Word::of(mark).is_some(),
                            "{shell:?}: {mark}"
                        );
                    }
                    goes_away(&trial);
                });
            }
        });
    }

    /// What takes the samples writes where the command prints its errors, so it would hold the connection open.
    #[test]
    fn it_ends_by_itself_when_its_script_is_killed_and_when_nobody_listens() {
        let dir = with_gpus();
        thread::scope(|scope| {
            for (number, shell) in shells().into_iter().enumerate() {
                for is_killed in [true, false] {
                    let (folder, shell) = (dir.path(), shell.clone());
                    scope.spawn(move || {
                        let trial = format!("lost-{}-{number}-{is_killed}", std::process::id());
                        let (held, waits) = held(folder, &trial);
                        let mut child = begins(&shell, folder, &trial, &waits);
                        // Both scripts, the command and what tells of the GPUs, with what one of them waits with.
                        until(&trial, |left| left.len() >= 5);
                        let stays = if is_killed {
                            child.kill().expect("killed");
                            // Its number is still taken until somebody has asked how it ended.
                            child.wait().expect("ended");
                            2
                        } else {
                            drop(child.stderr.take());
                            3
                        };
                        // The command goes on, with what it waits with, and what takes the samples is gone all the same.
                        until(&trial, |left| left.len() <= stays);
                        fs::remove_file(&held).expect("removed");
                        child.wait().expect("ended");
                        goes_away(&trial);
                    });
                }
            }
        });
    }
}
