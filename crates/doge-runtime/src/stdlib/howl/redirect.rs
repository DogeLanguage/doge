//! Following HTTP redirects the way the Fetch standard does: which statuses
//! are followed, what a redirected request keeps, and where it goes next.

use crate::display::Quoted;
use crate::error::{DogeError, DogeResult};

use super::http::Payload;

/// The most redirects one request follows, the Fetch standard's limit.
pub(super) const MAX_REDIRECTS: usize = 20;

/// The statuses whose `Location` a request follows (RFC 9110 §15.4).
const REDIRECT_STATUSES: [u16; 5] = [301, 302, 303, 307, 308];

/// Dropped on a redirect to another origin, so credentials meant for one server
/// never reach another.
const CREDENTIAL_HEADERS: [&str; 3] = ["authorization", "cookie", "proxy-authorization"];

/// Dropped with the body when a redirect turns a request into a GET.
const BODY_HEADERS: [&str; 4] = [
    "content-encoding",
    "content-language",
    "content-location",
    "content-type",
];

/// One request of a fetch: the first, or one a redirect asked for.
pub(super) struct Hop {
    pub(super) method: String,
    pub(super) url: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) payload: Payload,
}

impl Hop {
    pub(super) fn new(
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        payload: Payload,
    ) -> Hop {
        Hop {
            method: method.to_string(),
            url: url.to_string(),
            headers,
            payload,
        }
    }

    /// The request a reply with `status` and `location` sends next, `None`
    /// when it is not a redirect to follow. `base` is this request's URL, and
    /// `shown` names it in an error.
    pub(super) fn follow(
        self,
        status: u16,
        location: Option<&str>,
        base: Option<ureq::RequestUrl>,
        shown: &str,
    ) -> DogeResult<Option<Hop>> {
        let (Some(location), Some(base), true) =
            (location, base, REDIRECT_STATUSES.contains(&status))
        else {
            return Ok(None);
        };
        let from = base.as_url();
        let next = from.join(location).map_err(|_| {
            DogeError::io_error(format!(
                "cannot fetch {shown}: the server redirected to {}, which is not a valid URL",
                Quoted(location)
            ))
        })?;
        if !matches!(next.scheme(), "http" | "https") {
            return Err(DogeError::io_error(format!(
                "cannot fetch {shown}: the server redirected to {next}, and howl speaks only http:// and https://"
            )));
        }
        let same_origin = next.origin() == from.origin();
        Ok(Some(self.redirected(status, next.to_string(), same_origin)))
    }

    /// A 303, or a 301 or 302 answering a POST, becomes a GET without its
    /// body; a 307 or 308 repeats the method and body.
    fn redirected(mut self, status: u16, next: String, same_origin: bool) -> Hop {
        let to_get = match status {
            303 => !matches!(self.method.as_str(), "GET" | "HEAD"),
            301 | 302 => self.method == "POST",
            _ => false,
        };
        if to_get {
            self.method = "GET".to_string();
            self.payload = Payload::Empty;
            self.headers
                .retain(|(name, _)| !BODY_HEADERS.contains(&name.to_ascii_lowercase().as_str()));
        }
        if !same_origin {
            self.headers.retain(|(name, _)| {
                !CREDENTIAL_HEADERS.contains(&name.to_ascii_lowercase().as_str())
            });
        }
        self.url = next;
        self
    }
}
