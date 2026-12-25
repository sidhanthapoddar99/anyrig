//! What runs on the server for a pull: a look at what is there, and `tar`.

use std::{ffi::OsStr, path::Path};

use super::super::{
    names::OF_ONE_SERVER,
    place::{NoFolder, both_places, whole},
};
use crate::script::word;

/// What stands on the server, by its own account.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Offered {
    pub(super) is_folder: bool,
    pub(super) path: String,
    pub(super) entries: u64,
    pub(super) bytes: u64,
}

pub(super) fn name_of(path: &str) -> &OsStr {
    Path::new(path).file_name().unwrap_or_default()
}

/// Finds out what stands on the server, and how much it is.
pub(super) fn look(from: &str, last: Option<&str>) -> String {
    let mut busy = String::new();
    for one in last.map(both_places).into_iter().flatten() {
        let folder = word(last.unwrap_or_default());
        let one = word(&one);
        busy += &format!("if [ -d {one}/placing ]; then say moving {folder} {one}; exit; fi\n");
    }
    format!(
        r#"say() {{ printf '%s\000' "$@"; }}
{busy}f={from}
if [ -d "$f" ]; then
  cd -- "$f" || {{ say closed; exit; }}
  p=$(pwd -P); k=folder; w=.
elif [ -f "$f" ]; then
  n=${{f##*/}}; d=${{f%/*}}
  cd -- "$d/" || {{ say closed; exit; }}
  p=$(pwd -P); p=${{p%/}}/$n; k=file; w=./$n
elif [ -e "$f" ] || [ -L "$f" ]; then say odd; exit
else say none; exit
fi
if stat -c %s . >/dev/null 2>&1; then size='stat -c %s'
elif stat -f %z . >/dev/null 2>&1; then size='stat -f %z'
else size=; fi
sizes() {{
  if [ $k = file ]; then wc -c <"$w"
  elif [ -n "$size" ]; then find . -type f -exec $size {{}} +
  else find . -type f -exec sh -c 'for f; do wc -c <"$f"; done' sh {{}} +
  fi 2>/dev/null
}}
b=$(sizes | {{ b=0; while read -r s; do b=$((b+s)); done; echo $b; }})
c=1; [ $k = file ] || c=$(find . -exec printf '%.0sx' {{}} + 2>/dev/null | wc -c)
say $k "$p" $c "$b""#,
        from = whole(from),
    )
}

pub(super) fn offered(said: &[u8]) -> Result<Offered, NoFolder> {
    let words: Vec<_> = said.split(|byte| *byte == 0).collect();
    let text = |at: usize| {
        let word = words.get(at).copied().unwrap_or_default();
        std::str::from_utf8(word).ok().map(str::trim)
    };
    let path = |at| {
        let path = text(at)?;
        let is_fine = path.starts_with('/') && !path.chars().any(char::is_control);
        is_fine.then(|| path.to_owned())
    };
    let is_folder = match text(0) {
        Some("folder") => true,
        Some("file") => false,
        Some("none") => return Err(NoFolder::Closed),
        Some("closed") => return Err(NoFolder::Closed),
        Some("odd") => return Err(NoFolder::Odd),
        Some("moving") => {
            let both = path(1).zip(path(2)).ok_or(NoFolder::Strange)?;
            return Err(NoFolder::Moving {
                folder: both.0,
                beside: both.1,
            });
        }
        _ => return Err(NoFolder::Strange),
    };
    let number = |at| text(at).and_then(|text| text.parse().ok());
    let (path, (entries, bytes)) = path(1)
        .zip(number(2).zip(number(3)))
        .ok_or(NoFolder::Strange)?;
    Ok(Offered {
        is_folder,
        path,
        entries,
        bytes,
    })
}

/// Sends it as a stream, and behind that the code of `tar`, because some of them end the same way when a
/// file could not be read. A save leaves out what belongs to that one server: the output of the job in there
/// grows while `tar` reads it, and `tar` calls that an error.
pub(super) fn send(offered: &Offered, secret: &str, is_save: bool) -> String {
    let name = String::from_utf8_lossy(name_of(&offered.path).as_encoded_bytes()).into_owned();
    let what = if offered.is_folder { "." } else { &name };
    let path = if offered.is_folder {
        offered.path.clone()
    } else {
        let folder = Path::new(&offered.path).parent();
        folder
            .unwrap_or(Path::new("/"))
            .to_string_lossy()
            .into_owned()
    };
    let without = OF_ONE_SERVER.map(|name| format!("--exclude={name}"));
    let without = if is_save {
        without.join(" ")
    } else {
        String::new()
    };
    format!(
        r#"cd -- {path} || exit 1
w={what}
[ "$w" = . ] || w=./$w
# A file that was named is sent itself, also when its name is a link to it.
h=; if [ -L "$w" ] && [ -f "$w" ]; then h=h; fi
COPYFILE_DISABLE=1; export COPYFILE_DISABLE
without='{without}'
case $(tar --version 2>&1) in
  *GNU*) form=--format=gnu;;
  *bsdtar*|*libarchive*) form=--format=gnutar;;
  # What it cannot leave out is left out on this side.
  *) form=; [ -z "$without" ] || tar --help 2>&1 | head -c 99999 | grep -q -e --exclude || without=;;
esac
tar $form $without -c${{h}}f - "$w"
c=$?
printf '%s %s\n' {secret} $c
exit $c"#,
        path = word(&path),
        what = word(what),
    )
}
