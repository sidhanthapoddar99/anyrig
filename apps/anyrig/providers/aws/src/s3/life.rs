//! The rules by which AWS deletes from a bucket by itself. A request always writes all of them, so the ones that are
//! there are read first. One that anyrig did not write goes back word for word.

use anyrig_provider_contract::{AgeRule, Failure, FailureKind, Sooner};
use roxmltree::Node;

use super::{
    Name,
    bucket::{PAUSE, TRIES},
    read, with_document,
};
use crate::{
    call::Caller,
    refused::Refused,
    sign,
    xml::{self, Unreadable},
};

const UNFINISHED: &str = "anyrig-unfinished";
const AGE: &str = "anyrig-age-";
const LOOK: &str = "s3:GetLifecycleConfiguration";
/// AWS takes this many rules.
const MOST: usize = 1000;
/// From which size on a rule moves files to a cheaper place. A request without it would change that for the rules of a
/// person, so it goes back as it came.
const SMALL: &str = "x-amz-transition-default-minimum-object-size";

/// One rule of anyrig's.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    id: String,
    prefix: String,
    /// `None` for the one rule that ends the pieces of a broken copy.
    days: Option<u32>,
}

impl Rule {
    /// Pieces of a copy that nobody finished go after a day, because they bill and show in no list of files.
    fn unfinished() -> Self {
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

    /// Whether it deletes by age what `new` does not.
    fn reaches_further(&self, new: &Self) -> bool {
        self.days.is_some() && self.prefix != new.prefix && new.prefix.starts_with(&self.prefix)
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
}

/// One rule as AWS shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    id: Option<String>,
    /// When it is exactly one that anyrig writes.
    own: Option<Rule>,
    text: String,
    /// Below which prefix it deletes by age, and after how many days. The days are missing when it names a day of the
    /// calendar.
    deletes: Option<(String, Option<u32>)>,
}

impl Found {
    fn read(rule: Node<'_, '_>) -> Self {
        let id = xml::text(rule, "ID");
        let filter = xml::child(rule, "Filter");
        let filter = filter.map(|its| xml::child(its, "And").unwrap_or(its));
        // Very old rules have their prefix without a filter around it.
        let prefix = filter
            .and_then(|its| xml::child(its, "Prefix"))
            .or_else(|| xml::child(rule, "Prefix"));
        let prefix = prefix.and_then(|its| its.text()).unwrap_or_default();
        let is_on = xml::text(rule, "Status") == Some("Enabled");
        let days = xml::text(rule, "Expiration/Days").and_then(|days| days.parse().ok());
        let deletes = days.is_some() || xml::text(rule, "Expiration/Date").is_some();
        // No file of anyrig's has a tag, so a rule for files with one takes none of them.
        let has_tag = filter.is_some_and(|its| xml::child(its, "Tag").is_some());
        let own = days.map_or_else(Rule::unfinished, |days| Rule::age(prefix, days));
        let text = &rule.document().input_text()[rule.range()];
        Self {
            own: (id == Some(&own.id) && is_like(rule, &own)).then_some(own),
            id: id.map(str::to_owned),
            text: text.to_owned(),
            deletes: (is_on && deletes && !has_tag).then(|| (prefix.to_owned(), days)),
        }
    }
}

/// Whether a rule says what anyrig writes for this one, and not a word more.
fn is_like(rule: Node<'_, '_>, own: &Rule) -> bool {
    let words = |node: Node<'_, '_>| {
        let mut words: Vec<_> = node
            .descendants()
            .filter(Node::is_element)
            .map(|one| {
                let is_last = one.children().all(|child| !child.is_element());
                let text = one.text().filter(|_| is_last).unwrap_or_default();
                (one.tag_name().name().to_owned(), text.to_owned())
            })
            // A prefix of nothing is the same as none.
            .filter(|(name, text)| name != "Prefix" || !text.is_empty())
            .collect();
        // AWS gives the parts of a rule back in an order of its own.
        words.sort();
        words
    };
    roxmltree::Document::parse(&own.text())
        .is_ok_and(|document| words(document.root_element()) == words(rule))
}

/// All rules of a bucket.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Life {
    rules: Vec<Found>,
    small: Option<String>,
}

/// What a request writes.
pub(super) struct Written {
    rules: Vec<String>,
    small: Option<String>,
}

impl Written {
    /// What a new bucket gets.
    pub(super) fn first() -> Self {
        Life::default().with(None)
    }
}

impl Life {
    fn has(&self, rule: &Rule) -> bool {
        self.rules.iter().any(|one| one.own.as_ref() == Some(rule))
    }

    /// Whether this rule stands there, and none of anyrig's that reaches further.
    fn is_right(&self, new: &Rule) -> bool {
        let mut own = self.rules.iter().filter_map(|one| one.own.as_ref());
        self.has(new) && !own.any(|one| one.reaches_further(new))
    }

    /// The rules to write, with the one for unfinished copies, which every bucket has.
    fn with(&self, new: Option<&Rule>) -> Written {
        let unfinished = Rule::unfinished();
        let all: Vec<_> = new.into_iter().chain([&unfinished]).collect();
        let stays = |one: &&Found| {
            // AWS takes no two rules with one name.
            let is_renewed = all.iter().any(|rule| one.id.as_ref() == Some(&rule.id));
            let own = one.own.as_ref();
            !is_renewed && !own.is_some_and(|its| all.iter().any(|new| its.reaches_further(new)))
        };
        let others = self.rules.iter().filter(stays).map(|one| one.text.clone());
        Written {
            rules: others.chain(all.iter().map(|rule| rule.text())).collect(),
            small: self.small.clone(),
        }
    }

    /// The rules of a person's that delete sooner than this one.
    fn sooner(&self, new: &Rule) -> Vec<Sooner> {
        let than = (new.prefix.as_str(), new.days.unwrap_or(u32::MAX));
        let others = self.rules.iter().filter(|one| one.own.is_none());
        let sooner = others.filter_map(|one| {
            let (prefix, days) = one.deletes.as_ref()?;
            Sooner::than(than, one.id.as_deref(), prefix, *days)
        });
        sooner.collect()
    }
}

impl Caller {
    pub(super) async fn delete_after(
        &self,
        name: Name<'_>,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        let refuse = |why: &str| Err(Failure::new(FailureKind::Unsupported, why));
        if days == 0 {
            return refuse("AWS deletes files after a day at the soonest");
        }
        let new = Rule::age(prefix, days);
        let mut life = self.life(name).await?;
        if !life.is_right(&new) {
            let written = life.with(Some(&new));
            if written.rules.len() > MOST {
                return refuse("The bucket has as many rules as AWS takes");
            }
            self.write_life(name, &written).await?;
            // A new rule can take some minutes until every part of AWS shows it.
            for again in 0..TRIES {
                if again > 0 {
                    self.clock.sleep(PAUSE).await;
                }
                life = self.life(name).await?;
                if life.is_right(&new) {
                    break;
                }
            }
        }
        Ok(AgeRule {
            is_shown: life.is_right(&new),
            sooner: life.sooner(&new),
        })
    }

    /// Makes sure that pieces which nobody finishes go by themselves. A program that was killed while it made the
    /// bucket left it without that rule, and nothing else shows it.
    pub(super) async fn end_unfinished(&self, name: Name<'_>) -> Result<(), Refused> {
        let life = self.life(name).await?;
        if life.has(&Rule::unfinished()) {
            return Ok(());
        }
        self.write_life(name, &life.with(None)).await
    }

    async fn life(&self, name: Name<'_>) -> Result<Life, Refused> {
        let mut call = name.call("GET", LOOK);
        call.query = vec![("lifecycle", String::new())];
        let answer = match self.send(&call).await {
            Ok(answer) => answer,
            Err(no) if no.code == "NoSuchLifecycleConfiguration" => return Ok(Life::default()),
            Err(other) => return Err(other),
        };
        let rules = read(&answer, LOOK, "LifecycleConfiguration", |root| {
            Ok::<_, Unreadable>(xml::each(root, "Rule").map(Found::read).collect())
        })?;
        Ok(Life {
            rules,
            small: answer.header(SMALL).map(str::to_owned),
        })
    }

    pub(super) async fn write_life(
        &self,
        name: Name<'_>,
        written: &Written,
    ) -> Result<(), Refused> {
        let document = format!(
            "<LifecycleConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">{}\
             </LifecycleConfiguration>",
            written.rules.concat()
        );
        let mut call = with_document(name.call("PUT", "s3:PutLifecycleConfiguration"), &document);
        call.query = vec![("lifecycle", String::new())];
        let small = written.small.clone();
        call.headers.extend(small.map(|small| (SMALL, small)));
        self.send(&call).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use roxmltree::Document;

    use super::*;

    fn life(rules: &[&str]) -> Life {
        let text = format!("<All>{}</All>", rules.concat());
        let document = Document::parse(&text).expect("XML");
        let rules = xml::each(document.root_element(), "Rule").map(Found::read);
        Life {
            rules: rules.collect(),
            small: None,
        }
    }

    const THEIRS: &str = "<Rule><ID>mine</ID><Filter><Prefix/></Filter><Status>Enabled</Status>\
                          <Transition><Days>1</Days><StorageClass>GLACIER</StorageClass></Transition>\
                          <Expiration><Days>3</Days></Expiration></Rule>";

    #[test]
    fn a_rule_is_read_as_it_was_written_in_any_order() {
        for rule in [Rule::unfinished(), Rule::age("cache/a&b/", 7)] {
            assert!(life(&[&rule.text()]).has(&rule));
        }
        let rule = Rule::age("a/", 7);
        let turned = format!(
            "<Rule><Expiration><Days>7</Days></Expiration><ID>{}</ID>\n<Status>Enabled</Status>\
             <Filter><Prefix>a/</Prefix></Filter></Rule>",
            rule.id
        );
        assert!(life(&[&turned]).has(&rule));
        // Somebody switched it off, or made more of it. Then it is not anyrig's word any more.
        for changed in [
            rule.text().replace("Enabled", "Disabled"),
            rule.text().replace(
                "<Expiration>",
                "<Transition><Days>1</Days></Transition><Expiration>",
            ),
        ] {
            assert!(!life(&[&changed]).has(&rule), "{changed}");
        }
    }

    #[test]
    fn a_wider_rule_of_anyrig_s_goes_and_one_of_a_person_s_goes_back_word_for_word() {
        let (wide, new) = (Rule::age("", 31), Rule::age("anyrig/saves/", 31));
        let before = life(&[&wide.text(), THEIRS, &Rule::unfinished().text()]);
        assert!(!before.is_right(&new));
        let written = before.with(Some(&new)).rules;
        assert_eq!(written, [THEIRS, &new.text(), &Rule::unfinished().text()]);
        let written: Vec<_> = written.iter().map(String::as_str).collect();
        let after = life(&written);
        assert!(after.is_right(&new));
        assert_eq!(
            after.sooner(&new),
            [Sooner {
                rule: Some("mine".to_owned()),
                days: Some(3)
            }]
        );
        assert_eq!(after.sooner(&Rule::age("anyrig/saves/", 3)), []);
    }

    #[test]
    fn a_rule_that_takes_no_save_is_not_named() {
        let new = Rule::age("anyrig/saves/", 31);
        for (from, to) in [
            ("Enabled", "Disabled"),
            ("<Prefix/>", "<Prefix>photos/</Prefix>"),
            (
                "<Prefix/>",
                "<And><Prefix/><Tag><Key>a</Key><Value>b</Value></Tag></And>",
            ),
            ("<Expiration><Days>3</Days></Expiration>", ""),
        ] {
            assert_eq!(life(&[&THEIRS.replace(from, to)]).sooner(&new), [], "{to}");
        }
        let on_a_day = THEIRS.replace("<Days>3</Days>", "<Date>2027-01-01T00:00:00Z</Date>");
        assert_eq!(life(&[&on_a_day]).sooner(&new)[0].days, None);
    }
}
