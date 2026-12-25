//! The provider's own command line, for what anyrig does not cover.

/// How the provider's own command line uses this login, and in which region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// The name of the program, as a shell finds it.
    pub program: &'static str,
    /// What stands before the words of a person: which login, and which region.
    pub before: Vec<String>,
    /// Every variable that begins with this can point the program at another login or another place, so it gets
    /// none of them.
    pub variables: &'static str,
    /// Those that it gets all the same.
    pub kept: &'static [&'static str],
    /// Those that it always gets, with this value.
    pub set: &'static [(&'static str, &'static str)],
    /// Where a person gets it.
    pub install: &'static str,
}

/// What words for that program would do, as far as anyrig has to know. A list of what starts a server is never
/// complete, so what is on no list counts as [`Does::CannotTell`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// They start nothing that runs on.
    StartsNothing,
    /// They start servers, or make the provider start some.
    Starts,
    /// Nobody here knows whether they do.
    CannotTell,
    /// They name another login or region than the chosen one.
    ChoosesAnother,
}
