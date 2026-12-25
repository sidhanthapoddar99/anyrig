//! The server that is spoken of: a rented one, or one of the person's own.

use anyrig_inventory::{
    standing::OwnState,
    view::{OwnServerView, ServerView},
};
use anyrig_types::{
    id::RecordId,
    money::Usd,
    server::ServerState,
    units::{self, OwnPrice},
    words::price,
};
use jiff::{SignedDuration, Timestamp};

pub(crate) struct Subject<'a> {
    pub(crate) id: &'a RecordId,
    pub(crate) name: &'a str,
    pub(crate) project: Option<&'a String>,
    pub(crate) server_type: Option<&'a str>,
    pub(crate) price_per_hour: Option<Usd>,
    pub(crate) price: String,
    own_price: Option<&'a OwnPrice>,
    pub(crate) open: bool,
    pub(crate) is_gone: bool,
    pub(crate) is_own: bool,
    /// The pool in which it waits, and since when.
    pub(crate) waits: Option<(Timestamp, &'a str)>,
    /// When its pool gave it to somebody.
    pub(crate) given_at: Option<Timestamp>,
    /// Why nobody can look at it from here. Nothing for every other server.
    pub(crate) no_look: Option<String>,
}

impl<'a> Subject<'a> {
    pub(crate) fn rented(server: &'a ServerView) -> Self {
        Self {
            id: &server.id,
            name: &server.name,
            project: server.project.as_ref(),
            server_type: Some(&server.server_type),
            price_per_hour: Some(server.price_per_hour),
            price: server.price.clone(),
            own_price: server.own_price.as_ref(),
            open: server.open,
            is_gone: server.state == ServerState::Gone,
            is_own: false,
            waits: server
                .started_for
                .as_ref()
                .filter(|its| its.waits())
                .map(|its| (server.begin(), its.name.as_str())),
            given_at: server.started_for.as_ref().and_then(|its| its.given_at),
            no_look: no_look(server),
        }
    }

    /// Nothing for one that nobody has confirmed, because nothing was ever sent to it.
    pub(crate) fn own(server: &'a OwnServerView) -> Option<Self> {
        Some(Self {
            id: server.id.as_ref()?,
            name: &server.name,
            project: None,
            server_type: None,
            price_per_hour: server.price_per_hour,
            price: server
                .price_per_hour
                .map_or_else(|| "free".to_owned(), price),
            own_price: None,
            open: server.state != OwnState::NotInTheFile,
            is_gone: false,
            is_own: true,
            waits: None,
            given_at: None,
            no_look: None,
        })
    }

    /// What this time costs in dollars. Nothing for an own server, because nobody bills it, and nothing where the
    /// account pays in units, because nobody saves dollars there.
    pub(super) fn cost(&self, time: SignedDuration) -> Option<Usd> {
        self.worth(time).filter(|_| self.own_price.is_none())
    }

    fn worth(&self, time: SignedDuration) -> Option<Usd> {
        self.price_per_hour
            .filter(|_| !self.is_own)?
            .per_hour_for(time)
    }

    /// The same in words, with the units where the account pays in those.
    pub(super) fn cost_words(&self, time: SignedDuration) -> Option<String> {
        let units = self.own_price.and_then(|own| own.for_time(time));
        Some(units::spent(self.worth(time)?, self.own_price, units))
    }
}

fn no_look(server: &ServerView) -> Option<String> {
    if !server.mine {
        return Some("it belongs to another computer, and only that one can look at it".to_owned());
    }
    (!server.has_ssh).then(|| {
        format!(
            "nobody looks at it from outside, because that would keep it awake. To see what it does while a \
             command runs: anyrig exec --sample {} -- <command>",
            server.id
        )
    })
}
