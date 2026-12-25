//! The rule by which a provider deletes the files of a bucket by their age.

/// What stands in a bucket after anyrig asked for its rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgeRule {
    /// Whether the provider shows exactly the rule that was asked for, and none of anyrig's that reaches further. A
    /// provider can take a rule and show it only some minutes later.
    pub is_shown: bool,
    /// The rules of a person's that delete something below the same prefix sooner. They stay as they are.
    pub sooner: Vec<Sooner>,
}

/// A rule that anyrig did not write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sooner {
    /// Its name at the provider, where rules have one.
    pub rule: Option<String>,
    /// After how many days it deletes. Nothing when it goes by something else than the age, such as a day of the
    /// calendar.
    pub days: Option<u32>,
}

impl Sooner {
    /// Such a rule for everything below `its_prefix`, when it deletes something below `prefix` before that is `days`
    /// old.
    pub fn than(
        (prefix, days): (&str, u32),
        rule: Option<&str>,
        its_prefix: &str,
        its_days: Option<u32>,
    ) -> Option<Self> {
        let meets = its_prefix.starts_with(prefix) || prefix.starts_with(its_prefix);
        let is_sooner = its_days.is_none_or(|its| its < days);
        (meets && is_sooner).then(|| Self {
            rule: rule.map(str::to_owned),
            days: its_days,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_sooner_only_where_both_reach_and_when_it_is_earlier() {
        let is_sooner =
            |its_prefix, days| Sooner::than(("mine/", 30), Some("x"), its_prefix, days).is_some();
        assert!(is_sooner("", Some(29)) && is_sooner("mi", Some(1)));
        assert!(is_sooner("mine/a/", Some(29)) && is_sooner("mine/", None));
        assert!(!is_sooner("", Some(30)) && !is_sooner("mine/a/", Some(31)));
        assert!(!is_sooner("yours/", Some(1)) && !is_sooner("yours/", None));
    }
}
