//! What the project file in force makes of a start. It only ever makes less of what the person's own config
//! allows, and it fills in what nobody said.

use std::collections::BTreeMap;

use anyrig_config::{Account, Config, Project};
use anyrig_types::cause::{Cause, Refusal};

use crate::form::{Field, Wrong};

fn refused(field: Field, project: &Project, what: &str, fix: &str) -> Wrong {
    Wrong {
        field: Some(field),
        refusal: Refusal::new(
            Cause::Project,
            format!("The project file {} {what}", project.file),
            fix,
        ),
    }
}

/// Refuses an account of a provider that the project does not use.
pub(crate) fn may_pay(config: &Config, name: &str, account: &Account) -> Result<(), Wrong> {
    let Some(project) = &config.project else {
        return Ok(());
    };
    if project.providers.contains(&account.provider) {
        return Ok(());
    }
    let provider = &account.provider;
    let allows = if project.providers.is_empty() {
        "allows no provider".to_owned()
    } else {
        format!("allows only {}", project.providers.join(" and "))
    };
    Err(refused(
        Field::Account,
        project,
        &format!("{allows}, and account {name} is at {provider}"),
        &format!("Choose another account, or add {provider} to the `providers` of that file"),
    ))
}

/// The region: the one that was asked for, or else the project's, or else the account's.
pub(crate) fn region(
    config: &Config,
    asked: Option<&String>,
    account: &Account,
) -> Result<Option<String>, Wrong> {
    let project = config.project.as_ref();
    let its = project.and_then(|project| Some((project, project.region.as_ref()?)));
    match (its, asked) {
        (Some((project, only)), Some(asked)) if asked != only => Err(refused(
            Field::Region,
            project,
            &format!("allows only the region {only}, and {asked} was asked for"),
            "Leave the region out, or change it in that file",
        )),
        (Some((_, only)), _) => Ok(Some(only.clone())),
        (None, asked) => Ok(asked.or(account.region.as_ref()).cloned()),
    }
}

/// The project of the server, which a file in force has the word on.
pub(crate) fn name(config: &Config, asked: Option<&String>) -> Result<Option<String>, Wrong> {
    match (&config.project, asked) {
        (Some(project), Some(asked)) if *asked != project.name => Err(refused(
            Field::Project,
            project,
            &format!("belongs to {}, and {asked} was asked for", project.name),
            "Leave the project out, or start it from another folder",
        )),
        (Some(project), _) => Ok(Some(project.name.clone())),
        (None, asked) => Ok(asked.cloned()),
    }
}

/// The labels that were asked for, and the ones of the project beside them.
pub(crate) fn labels(
    config: &Config,
    mut asked: BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, Wrong> {
    let Some(project) = &config.project else {
        return Ok(asked);
    };
    for (name, value) in &project.labels {
        let own = asked.entry(name.clone()).or_insert_with(|| value.clone());
        if own != value {
            return Err(refused(
                Field::Labels,
                project,
                &format!("sets the label {name} to {value}, and {own} was asked for"),
                &format!("Leave the label {name} out, or change it in that file"),
            ));
        }
    }
    Ok(asked)
}

/// Refuses a start whose project file is not the one that the person saw with the price.
pub fn is_as_seen(now: Option<&Project>, seen: Option<&Project>) -> Result<(), Refusal> {
    if now == seen {
        return Ok(());
    }
    let what = match (now, seen) {
        (Some(now), Some(_)) => format!("The project file changed since you saw it: {}", now.file),
        (Some(now), None) => format!(
            "There is a project file now that you have not seen: {}",
            now.file
        ),
        (None, _) => "The project file that you saw is gone".to_owned(),
    };
    Err(Refusal::new(
        Cause::Project,
        format!("{what}. Nothing was started"),
        "Look at the start again, with what is in force now",
    ))
}
