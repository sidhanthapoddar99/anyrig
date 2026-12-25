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

/// Stands before the command. Everything that it starts runs beside the command, and never holds up its end.
///
/// - `p` says how large the server is, and picks its disks and its network devices. What only stands for another
///   one, such as a volume group or a bridge, would count everything twice.
/// - `r` sends one reading of what the kernel has counted since the server started. The averages are made here
///   and not there, so a reading that is lost makes a gap and no wrong number.
/// - `e` ends what was started, and looks first whether that is still its own.
/// - The loop sleeps to the next whole second of the server's own clock, so that it never falls behind. A server
///   whose `sleep` knows only whole seconds drifts a little.
/// - Nothing here catches a signal, because the shells differ in when they notice one.
/// - All of it ends within a second when the script is gone or when nobody listens any more.
pub(crate) const BEGIN: &str = r#"p() {
  n=0 D= N=
  while read -r k v; do case $k in cpu) ;; cpu*) n=$((n+1));; *) break;; esac; done </proc/stat
  read -r k t v </proc/meminfo
  for x in /sys/block/*; do
    case ${x##*/} in loop*|ram*|zram*|dm-*|md*|zd*|sr*|fd*|nbd*|nvme*c*n*) ;; *) D="$D $x/stat";; esac
  done
  for x in /sys/class/net/*; do
    [ -e "$x/device" ] && [ ! -e "$x/master/device" ] && N="$N $x/statistics"
  done
  [ -n "$N" ] || for x in /sys/class/net/*; do
    [ "$x" = /sys/class/net/lo ] || N="$N $x/statistics"
  done
  m "h $n $t"
}
r() {
  read -r u v </proc/uptime && read -r v a b c d e f h i v </proc/stat || return
  while read -r k v w; do
    case $k in MemFree:) y=$v;; MemAvailable:) y=$v; break;; esac
  done </proc/meminfo
  o=0 z=0 q=0 s=0
  for x in $D; do read -r v v g v v v j v <"$x" && o=$((o+g)) z=$((z+j)); done
  for x in $N; do
    read -r v <"$x/rx_bytes" && q=$((q+v))
    read -r v <"$x/tx_bytes" && s=$((s+v))
  done
  m "$1 $u $a $b $c $d $e $f $h $i $y $o $z $q $s"
}
e() { for x in "$@"; do read -r v v v k v <"/proc/$x/stat" && [ "$k" = $$ ] && kill "$x"; done; }
S= G=
if [ -r /proc/uptime ]; then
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
  if command -v nvidia-smi >/dev/null; then
    ANYRIG_SAMPLER=1 nvidia-smi --query-gpu=index,utilization.gpu,memory.used,memory.total \
      --format=csv,noheader,nounits -l 1 </dev/null 3>&- |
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
        path::Path,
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
        let script = crate::script::plain("5ec", &id, &words, true);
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

    /// The marks of the script, until nobody can write any more of them.
    fn marks(child: &mut Child) -> Vec<String> {
        let mut all = Vec::new();
        let errors = child.stderr.as_mut().expect("a pipe");
        errors.read_to_end(&mut all).expect("read");
        let parts = Marks::new("5ec").take(&all);
        let mark = |part| match part {
            Part::Mark(word) => word,
            Part::Text(text) => panic!("{:?} is no mark", String::from_utf8_lossy(&text)),
        };
        parts.into_iter().map(mark).collect()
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
        let begun = Instant::now();
        while !left(trial).is_empty() {
            assert!(
                begun.elapsed() < Duration::from_secs(30),
                "{:?}",
                left(trial)
            );
            thread::sleep(Duration::from_millis(50));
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
                    let command = "[ -z \"$ANYRIG_SAMPLER$S$G$D$N\" ] || exit 8; sleep 2.6; exit 7";
                    let mut child = begins(&shell, folder, &trial, command);
                    let marks = marks(&mut child);
                    assert_eq!(child.wait().expect("ended").code(), Some(7), "{shell:?}");
                    let count =
                        |kind: &str| marks.iter().filter(|mark| mark.starts_with(kind)).count();
                    assert_eq!(count("h "), 1, "{shell:?}: {marks:?}");
                    assert_eq!(count("e "), 1, "{shell:?}: {marks:?}");
                    // One at the beginning and one at each whole second, of which there are two at the least.
                    assert!(count("s ") >= 3, "{shell:?}: {marks:?}");
                    assert!(
                        count("g 0, 50, ") >= 2 && count("g 1, 70, ") >= 2,
                        "{shell:?}: {marks:?}"
                    );
                    assert_eq!(marks.last().map(String::as_str), Some("code 7"));
                    for mark in &marks[..marks.len() - 1] {
                        assert!(
                            crate::samples::Word::of(mark).is_some(),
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
                        let mut child = begins(&shell, folder, &trial, "exec sleep 3");
                        while left(&trial).len() < 4 {
                            thread::sleep(Duration::from_millis(20));
                        }
                        if is_killed {
                            child.kill().expect("killed");
                        } else {
                            drop(child.stderr.take());
                        }
                        child.wait().expect("ended");
                        // The command itself goes on for a while, and holds nothing.
                        if is_killed {
                            marks(&mut child);
                        }
                        goes_away(&trial);
                    });
                }
            }
        });
    }
}
