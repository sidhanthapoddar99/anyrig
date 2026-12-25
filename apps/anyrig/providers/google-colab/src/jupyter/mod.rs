//! Work on a session through the Jupyter server in it: code through a kernel, files through its own addresses.
//!
//! Google lets a request with an old token end in 404, the same as one for a file that is not there. So a 404
//! says nothing before the same request got a second one with a new token.

mod files;
mod follow;
mod interpreter;
mod kernels;
mod message;
mod ranges;
mod session;
mod socket;

use std::{ops::Range, sync::Arc};

use anyrig_http::Place;
use anyrig_provider_contract::{
    Failure,
    link::{Link, Outcome, Part},
};
use async_trait::async_trait;

use kernels::Kernels;
use session::Session;

/// The way into one session. It has no `Debug`, because the token opens the session to everybody.
pub(crate) struct Door {
    /// Where the session's Jupyter server answers, as Google gives it.
    pub(crate) url: String,
    pub(crate) token: String,
}

#[async_trait]
pub(crate) trait Doors: Send + Sync {
    /// The address and token of this session. With `fresh` a new token is asked for.
    async fn door(&self, id: &str, fresh: bool) -> Result<Door, Failure>;
}

pub(crate) fn link(doors: Arc<dyn Doors>, id: String, place: Place) -> Box<dyn Link> {
    Box::new(Jupyter {
        session: Session::new(doors, id, place),
        kernels: Kernels::default(),
    })
}

struct Jupyter {
    session: Session,
    kernels: Kernels,
}

#[async_trait]
impl Link for Jupyter {
    async fn code(
        &self,
        code: &str,
        out: &mut (dyn for<'a> FnMut(&'a [u8]) + Send),
    ) -> Result<Outcome, Failure> {
        self.kernels.run(&self.session, code, out).await
    }

    async fn interrupt(&self) -> Result<(), Failure> {
        self.kernels.interrupt(&self.session).await
    }

    async fn put(&self, path: &str, part: Part, bytes: &[u8]) -> Result<(), Failure> {
        files::put(&self.session, path, part, bytes).await
    }

    async fn size(&self, path: &str) -> Result<Option<u64>, Failure> {
        files::size(&self.session, path).await
    }

    async fn read(&self, path: &str, range: Range<u64>) -> Result<Vec<u8>, Failure> {
        files::read(&self.session, path, range).await
    }

    async fn remove(&self, path: &str) -> Result<(), Failure> {
        files::remove(&self.session, path).await
    }
}
