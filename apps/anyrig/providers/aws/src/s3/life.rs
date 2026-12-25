//! The rules by which AWS deletes from a bucket by itself. A request always writes all of them, so the ones that are
//! there are read first, and one that anyrig did not write stops the change.

use anyrig_provider_contract::{Failure, FailureKind};
use roxmltree::Node;

use super::{Name, read, with_document};
use crate::{
    call::Caller,
    refused::{Refused, unreadable},
    sign,
    xml::{self, Unreadable},
};

const UNFINISHED: &str = "anyrig-unfinished";
const AGE: &str = "anyrig-age-";
const LOOK: &str = "s3:GetLifecycleConfiguration";
/// AWS takes this many rules.
const MOST: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rule {
    id: String,
    prefix: String,
    /// `None` for the one rule that ends the pieces of a broken copy.
    days: Option<u32>,
}

impl Rule {
    /// Pieces of a copy that nobody finished go after a day, because they bill and show in no list of files.
    pub(super) fn unfinished() -> Self {
        Self {
            id: UNFINISHED.to_owned(),
            prefix: String::new(),
            days: None,
        }
    }

    fn age(prefix: &str, days: u32) -> Self {
        let sum = sign::sum(prefix.as_bytes());
        Self {
            id: format!("{AGE}{}", sign::hex(&sum.as_ref()[..16])),
            prefix: prefix.to_owned(),
            days: Some(days),
        }
    }

    fn text(&self) -> String {
        let what = match self.days {
            Some(days) => format!("<Expiration><Days>{days}</Days></Expiration>"),
            None => "<AbortIncompleteMultipartUpload><DaysAfterInitiation>1</DaysAfterInitiation>\
                     </AbortIncompleteMultipartUpload>"
                .to_owned(),
        };
        format!(
            "<Rule><ID>{}</ID><Filter><Prefix>{}</Prefix></Filter><Status>Enabled</Status>{what}</Rule>",
            self.id,
            xml::escaped(&self.prefix)
        )
    }

    fn read(rule: Node<'_, '_>) -> Result<Self, Unreadable> {
        let id = xml::needed(rule, "ID")?;
        let prefix = xml::child(rule, "Filter").and_then(|filter| xml::child(filter, "Prefix"));
        let prefix = prefix.and_then(|prefix| prefix.text()).unwrap_or_default();
        let days = xml::text(rule, "Expiration/Days").and_then(|days| days.parse().ok());
        let own = match days {
            None => Self::unfinished(),
            Some(days) => Self::age(prefix, days),
        };
        if own.id == id && own.prefix == prefix && xml::text(rule, "Status") == Some("Enabled") {
            Ok(own)
        } else {
            Err(format!("somebody else wrote its rule {id}"))
        }
    }
}

impl Caller {
    pub(super) async fn delete_after(
        &self,
        name: Name<'_>,
        prefix: &str,
        days: u32,
    ) -> Result<(), Failure> {
        let refuse = |why: &str| Err(Failure::new(FailureKind::Unsupported, why));
        if days == 0 {
            return refuse("AWS deletes files after a day at the soonest");
        }
        let mut rules = self.own_life(name).await?;
        let new = Rule::age(prefix, days);
        rules.retain(|rule| rule.id != new.id);
        rules.push(new);
        if rules.len() > MOST {
            return refuse("The bucket has as many rules as AWS takes");
        }
        Ok(self.write_life(name, &rules).await?)
    }

    /// Makes sure that pieces which nobody finishes go by themselves. A program that was killed while it made the
    /// bucket left it without that rule, and nothing else shows it.
    pub(super) async fn end_unfinished(&self, name: Name<'_>) -> Result<(), Refused> {
        if self.life(name).await?.contains(&Ok(Rule::unfinished())) {
            return Ok(());
        }
        let rules = self.own_life(name).await?;
        self.write_life(name, &rules).await
    }

    /// The rules to write, with the one for unfinished copies, which every bucket has.
    async fn own_life(&self, name: Name<'_>) -> Result<Vec<Rule>, Refused> {
        let rules: Result<Vec<_>, _> = self.life(name).await?.into_iter().collect();
        let mut rules = rules.map_err(|why| unreadable(LOOK, &why))?;
        if !rules.contains(&Rule::unfinished()) {
            rules.push(Rule::unfinished());
        }
        Ok(rules)
    }

    /// Each rule that is there, or why it is none of anyrig's.
    async fn life(&self, name: Name<'_>) -> Result<Vec<Result<Rule, Unreadable>>, Refused> {
        let mut call = name.call("GET", LOOK);
        call.query = vec![("lifecycle", String::new())];
        let answer = match self.send(&call).await {
            Ok(answer) => answer,
            Err(no) if no.code == "NoSuchLifecycleConfiguration" => return Ok(Vec::new()),
            Err(other) => return Err(other),
        };
        read(&answer, LOOK, "LifecycleConfiguration", |root| {
            Ok(xml::each(root, "Rule").map(Rule::read).collect())
        })
    }

    pub(super) async fn write_life(&self, name: Name<'_>, rules: &[Rule]) -> Result<(), Refused> {
        let rules: String = rules.iter().map(Rule::text).collect();
        let document = format!(
            "<LifecycleConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">{rules}\
             </LifecycleConfiguration>"
        );
        let mut call = with_document(name.call("PUT", "s3:PutLifecycleConfiguration"), &document);
        call.query = vec![("lifecycle", String::new())];
        self.send(&call).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use roxmltree::Document;

    use super::*;

    #[test]
    fn a_rule_is_read_as_it_was_written_and_a_stranger_s_stops_the_change() {
        for rule in [Rule::unfinished(), Rule::age("cache/a&b/", 7)] {
            let text = rule.text();
            let document = Document::parse(&text).expect("XML");
            assert_eq!(Rule::read(document.root_element()), Ok(rule));
        }
        let other = "<Rule><ID>mine</ID><Filter><Prefix/></Filter><Status>Enabled</Status>\
                     <Expiration><Days>3</Days></Expiration></Rule>";
        let document = Document::parse(other).expect("XML");
        assert!(Rule::read(document.root_element()).is_err());
    }
}
