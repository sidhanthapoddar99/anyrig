//! Finding the processes of a command on the server.

use anyrig_types::id::RecordId;

use super::{UNKNOWN, VARIABLE};
use crate::samples::there;

/// Defines `left`, which prints the number of every process that is left of a command, and nothing once none is.
///
/// - It says that nothing is left only after three looks in a row that found nothing. A look reads one process after
///   the other, so it misses a program that starts another one meanwhile and ends, as every daemon does twice.
/// - A process whose first thread has ended is shown as over and shows no variables, although its other threads work
///   on. So the number of its threads counts, and one of those is asked for the variables.
/// - A program that left the session and wrote over its own variables, as some servers do to show a title, is found by
///   nobody.
pub(super) fn left_of(run: &RecordId) -> String {
    format!(
        r#"look() {{
  if [ -r "$proc/self/stat" ]; then
    e=" $(grep -lsF {VARIABLE}={run} "$proc"/[0-9]*/environ | tr '\n' ' ')"
    for f in "$proc"/[0-9]*/stat; do
      i=${{f#"$proc"/}}; i=${{i%/stat}}
      [ "$i" = "$p" ] && continue
      {{ read -r s <"$f"; }} 2>/dev/null || continue
      set -- ${{s##*") "}}
      case $1 in
        Z) [ "${{18}}" -gt 1 ] || continue
          grep -qsF {VARIABLE}={run} "$proc/$i"/task/*/environ && {{ echo "$i"; continue; }};;
        X) continue;;
      esac
      case $e in *" $proc/$i/environ "*) echo "$i"; continue;; esac
      [ "$4" = "$p" ] && ! grep -qsF {sampler}= "$proc/$i/environ" || continue
      if [ -n "$it" ]; then echo "$i"; elif [ -z "$now" ]; then echo {UNKNOWN}; fi
    done
  else
    a=$(ps -A -o pid= -o pgid= -o stat=) || {{ echo {UNKNOWN}; return; }}
    echo "$a" | while read -r i g s; do
      case $s in Z*) continue;; esac
      if [ "$g" = "$p" ] && [ "$i" != "$p" ]; then
        if [ -n "$it" ]; then echo "$i"; elif [ -z "$now" ]; then echo {UNKNOWN}; fi
      fi
    done
  fi
}}
left() {{
  for n in 1 2 3; do
    a=$(look); [ -z "$a" ] || {{ echo "$a"; return; }}
  done
}}
"#,
        sampler = there::VARIABLE
    )
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, process::Command, time::Duration};

    use tempfile::TempDir;

    use super::super::ending::{ALL_GONE, What, stop_script};
    use super::*;

    /// The script of the command. It stands in no folder, because it is not looked for.
    const SCRIPT: u32 = 700;
    const RUN: &str = "rec_0000000000000000000000000a";

    /// What the kernel says of the processes, as a folder that a test changes between two looks.
    struct Kernel(TempDir);

    impl Kernel {
        fn new() -> Self {
            let its = Self(tempfile::tempdir().expect("a folder"));
            for (name, text) in [("self/stat", ""), ("sys/kernel/random/boot_id", "b-1\n")] {
                let path = its.at(name);
                fs::create_dir_all(path.parent().expect("a folder")).expect("made");
                fs::write(path, text).expect("written");
            }
            its
        }

        fn at(&self, name: &str) -> std::path::PathBuf {
            self.0.path().join("proc").join(name)
        }

        /// One process, with this state, in this session, with so many threads and these variables. Those of a thread
        /// that is not its first one stand in a folder of their own.
        fn has(
            &self,
            id: u32,
            (state, session, threads): (char, u32, u32),
            (its, of_a_thread): (&str, &str),
        ) {
            let folder = self.at(&id.to_string());
            let task = folder.join("task").join((id + 1).to_string());
            fs::create_dir_all(&task).expect("made");
            let rest = "0 -1 0 0 0 0 0 0 0 0 0 20 0";
            let stat =
                format!("{id} (a (b) c) {state} 1 {session} {session} {rest} {threads} 0 55\n");
            fs::write(folder.join("stat"), stat).expect("written");
            fs::write(folder.join("environ"), its).expect("written");
            fs::write(task.join("environ"), of_a_thread).expect("written");
        }

        /// What the script says. Before each look this shell code runs, and `$n` is the number of the look.
        fn asked(&self, what: What, before: &str) -> String {
            let count = self.0.path().join("looks");
            let id = RUN.parse().expect("an ID");
            // Each look calls `tr` once, after it asked for the variables and before it reads the first process.
            let hook = format!(
                "tr() {{ n=$(($(cat '{count}' 2>/dev/null || echo 0)+1)); echo $n >'{count}'; {before}\ncommand tr \"$@\"; }}\n\
                 kill() {{ mv \"$proc/$3\" \"$proc/over\"; }}\n",
                count = count.display()
            );
            let script = format!("{hook}{}", stop_script(SCRIPT, None, &id, what));
            let mut shell = Command::new("sh");
            shell.args(["-c", &script]);
            let output = shell
                .env("ANYRIG_TEST_PROC", self.0.path().join("proc"))
                .output();
            let output = output.expect("sh starts");
            assert!(Path::new(&count).exists(), "it looked: {output:?}");
            String::from_utf8(output.stdout)
                .expect("text")
                .trim()
                .to_owned()
        }
    }

    fn carries() -> String {
        format!("A=b\0{VARIABLE}={RUN}\0")
    }

    /// A daemon starts itself twice and ends each time, and the look comes to each of them when it is over already.
    #[test]
    fn what_began_while_a_look_read_the_others_is_found_by_the_next_one() {
        let kernel = Kernel::new();
        kernel.has(9, ('S', 9, 1), (&carries(), ""));
        fs::rename(kernel.at("9"), kernel.at("later")).expect("moved");
        let begins = "[ $n != 2 ] || mv \"$proc/later\" \"$proc/9\"";
        // The third look finds it, because the second one had asked for the variables before.
        assert_eq!(kernel.asked(What::Look, begins), "9");
    }

    /// The script reads the server one last time after the command. That is no part of the command.
    #[test]
    fn what_the_script_starts_at_its_own_end_is_not_named_as_left() {
        let kernel = Kernel::new();
        kernel.has(8, ('S', SCRIPT, 1), (&carries(), ""));
        kernel.has(9, ('S', SCRIPT, 1), ("A=b\0", ""));
        fs::rename(kernel.at("9"), kernel.at("later")).expect("moved");
        let comes_and_goes = "[ $n != 3 ] || mv \"$proc/later\" \"$proc/9\"\n\
                              [ $n != 4 ] || mv \"$proc/9\" \"$proc/gone\"";
        let what = What::End(Duration::ZERO);
        assert_eq!(kernel.asked(what, comes_and_goes), ALL_GONE);
    }

    /// The kernel shows a program whose first thread has ended as one that is over, and the others work on.
    #[test]
    fn a_program_whose_first_thread_has_ended_still_runs() {
        let kernel = Kernel::new();
        kernel.has(9, ('Z', SCRIPT, 1), ("", ""));
        assert_eq!(kernel.asked(What::Look, ":"), ALL_GONE);
        kernel.has(9, ('Z', SCRIPT, 2), ("", ""));
        assert_eq!(kernel.asked(What::Look, ":"), "9");
        // It left the session too, so only its variables say whose it is.
        kernel.has(9, ('Z', 9, 2), ("", &carries()));
        assert_eq!(kernel.asked(What::Look, ":"), "9");
        kernel.has(9, ('Z', 9, 2), ("", "A=b\0"));
        assert_eq!(kernel.asked(What::Look, ":"), ALL_GONE);
    }

    /// What takes the samples ends with the script, and nothing of anybody else is touched.
    #[test]
    fn neither_the_sampler_nor_a_stranger_is_left_of_a_command() {
        let kernel = Kernel::new();
        let sampler = format!("{}=1\0", there::VARIABLE);
        kernel.has(8, ('S', SCRIPT, 1), (&sampler, ""));
        kernel.has(9, ('S', 9, 1), ("A=b\0", ""));
        assert_eq!(kernel.asked(What::Look, ":"), ALL_GONE);
    }
}
