//! The delete itself. It goes on to its end once it has begun, whoever finishes it.

use anyrig_base::{lock::Lock, random, steps};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Body,
    words::clean,
};

use super::{Cleaned, Folder, Kept, RULES};
use crate::{
    Host,
    copy::place::{COMMON, MARK},
    script::{self, PROC, word},
};

impl Host<'_> {
    /// Deletes one folder that the look said may go. Everything is looked at again on the server right before.
    pub async fn clean(&self, folder: &Folder) -> Result<Cleaned, Refusal> {
        self.end()?;
        let cleaned = |problem| Cleaned {
            name: folder.name.clone(),
            path: folder.path.clone(),
            problem,
        };
        let stays = |why: Kept| {
            cleaned(Some(Refusal::new(
                Cause::InTheWay,
                format!(
                    "{} stays on the server: {}",
                    clean(&folder.path),
                    why.says()
                ),
                "Look at it with anyrig ssh. Then clean again",
            )))
        };
        match folder.stays {
            // An earlier clean may have died before it wrote that down.
            Some(Kept::Gone) => {
                self.forget_pushes(&folder.path)?;
                return Ok(cleaned(None));
            }
            // A delete that broke off looks like this too. The one before was agreed to.
            None | Some(Kept::Busy) => {}
            Some(why) => return Ok(stays(why)),
        }
        let work = self
            .work_folder()
            .ok_or_else(|| Refusal::internal("an own server has no work folder"))?;
        let access = self.access().await?;
        // The same turn that a push takes. Only pushes of this computer go into this folder.
        let (turn, _): (Lock, bool) = access.turn(&folder.path).await?;
        steps::reached("own.clean.turn");
        if folder.stays == Some(Kept::Busy) {
            return self.settle_clean(folder, &turn).await;
        }
        let id = random::record_id(self.clock.now())?;
        let said = access
            .step(&self.delete(&folder.path, &work, id.as_str()))
            .await?;
        steps::reached("own.clean.done");
        let word = String::from_utf8_lossy(&said.out).trim().to_owned();
        match word.as_str() {
            "placed" | "gone" => {
                self.forget_pushes(&folder.path)?;
                Ok(cleaned(None))
            }
            "stuck" | "" => Ok(cleaned(Some(Refusal::new(
                Cause::CannotTell,
                format!(
                    "Not all of {} could be deleted: {}",
                    clean(&folder.path),
                    clean(
                        said.err
                            .lines()
                            .last()
                            .unwrap_or("the server gave no reason")
                    )
                ),
                "Look at it with anyrig ssh. The next clean or push goes on where it stopped",
            )))),
            word => Ok(stays(Kept::of(word).unwrap_or(Kept::NotOurs))),
        }
    }

    /// Waits for whoever moves files there, or finishes what broke off: a push ends whole, and a delete goes on. It
    /// begins no delete of its own, because nobody agreed to that.
    async fn settle_clean(&self, folder: &Folder, turn: &Lock) -> Result<Cleaned, Refusal> {
        let (parent, name) = folder.path.rsplit_once('/').unwrap_or_default();
        let beside = format!("{parent}/.{name}.anyrig");
        let access = self.access().await?;
        access
            .settle_moving(&folder.path, &beside, Some(turn))
            .await?;
        let names = [folder.name.clone()];
        let now = self.folders(&names).await?.into_iter().next();
        let is_gone = now.is_none_or(|now| now.stays == Some(Kept::Gone));
        if is_gone {
            self.forget_pushes(&folder.path)?;
        }
        Ok(Cleaned {
            name: folder.name.clone(),
            path: folder.path.clone(),
            problem: (!is_gone).then(|| {
                Refusal::new(
                    Cause::InTheWay,
                    format!(
                        "{} stays on the server: files were being moved there until now",
                        clean(&folder.path)
                    ),
                    "Clean again",
                )
            }),
        })
    }

    /// The step that deletes. Once `placing` stands there it goes on to its end, whoever runs it: first the
    /// folder is moved away in one step, and only that is deleted.
    fn delete(&self, folder: &str, work: &str, id: &str) -> String {
        let run = r#"
d=${t%/*}; n=${t##*/}
fail() { echo stuck; echo "$1" >&2; exit 1; }
if [ ! -e "$m/placing/gone" ] && [ ! -L "$t" ] && [ -d "$t" ] &&
  [ "$(cat -- "$m/node")" = "$(node "$t")" ]; then
  # Once more, because a command may have begun there before `placing` stood here.
  if used "$t" || has_a_disk "$t"; then
    rm -rf -- "$m/placing" || fail 'the folder is in use'
    # A push that only waited for this goes on.
    [ -n "$cleans" ] && echo used || echo placed
    exit
  fi
  mv -- "$t" "$m/placing/gone" || fail 'the folder could not be moved away'
fi
if [ -d "$m/placing/gone" ] && [ ! -L "$m/placing/gone" ]; then
  [ "$(cat -- "$m/node")" = "$(node "$m/placing/gone")" ] || fail 'another folder stands there by now'
  rm -rf -- "$m/placing/gone" || fail 'some files could not be deleted'
fi
mv -- "$m" "$d/.$n.gone-$id" || fail 'the list of the last push could not be deleted'
echo placed
cd /; rm -rf -- "$d/.$n.gone-rec_"*
"#;
        let run = format!(
            "t={}\nm=\"${{t%/*}}/.${{t##*/}}.anyrig\"\nid={id}\n{PROC}{COMMON}{RULES}{run}",
            word(folder)
        );
        format!(
            r#"{MARK}{rules}
t={folder}; w={work}
[ ! -L "${{w%/*}}" ] && [ ! -L "$w" ] && [ "$(cd -P -- "$w" && pwd -P)" = "${{t%/*}}" ] || {{ echo not-ours; exit; }}
why=$(may_go "$t")
[ "$why" = may-go ] || {{ echo "$why"; exit; }}
m="${{t%/*}}/.${{t##*/}}.anyrig"
new=$m/clean-{id}
umask 077
mkdir -- "$new" && printf %s {run} >"$new/run" || {{ echo stuck; exit; }}
take_over "$new"
mv -- "$new" "$m/placing" || {{ echo stuck; exit; }}
cleans=1
. "$m/placing/run""#,
            rules = self.rules(),
            work = String::from_utf8_lossy(&script::place(work.as_ref())),
            folder = word(folder),
            run = word(&run),
        )
    }

    /// From now on a command runs as before the first push, and not in a folder that is gone.
    fn forget_pushes(&self, folder: &str) -> Result<(), Refusal> {
        let now = self.clock.now();
        for (mut record, copy) in self.pushes_that_stand()? {
            if copy.to != folder || copy.ended_at.is_none() {
                continue;
            }
            if let Body::Copy(copy) = &mut record.body {
                copy.cleaned_at = Some(now);
            }
            record.changed_at = now;
            self.store.write(|write| write.put(&record))?;
        }
        Ok(())
    }
}
