//! The paste-back end of T3 Code 669d8941e2's MCP sign-in
//! (`mcpSignIn.complete`): after approving, the browser lands on the agent's
//! own callback page, often a localhost page on another machine that never
//! loads. The person copies that address and `Provider::complete_mcp_sign_in`
//! hands it to the live agent, which finishes the OAuth exchange itself.

use serde::{Deserialize, Serialize};
use url::Url;

/// The longest pasted callback address a sign-in accepts.
pub const MAX_MCP_SIGN_IN_CALLBACK: usize = 16_384;

/// How `Provider::complete_mcp_sign_in` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "outcome", content = "failure")]
pub enum McpSignInFinish {
    /// The agent took the address and the server is signed in.
    SignedIn,
    Failed(McpSignInFailure),
}

/// Why a pasted address did not finish a sign-in. A fixed reason, never the
/// agent's own text, which can echo the address, a code or a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpSignInFailure {
    /// No sign-in of the server waits for its callback; start it again.
    NotPending,
    /// The text is not the callback address of this sign-in.
    WrongAddress,
    /// The callback page listens where the agent can't deliver it.
    UnreachableCallback,
    /// The agent refused the address; another paste may work.
    NotAccepted,
    /// The server or the agent turned the sign-in down.
    Rejected,
    /// The agent did not report how the sign-in ended in time.
    TimedOut,
    /// Signed in, but the server did not reconnect in this session.
    NotReconnected,
}

impl McpSignInFailure {
    /// Whether the sign-in still waits, so pasting another address may
    /// finish it; otherwise it must start again.
    pub fn keeps_sign_in(self) -> bool {
        matches!(self, Self::WrongAddress | Self::NotAccepted)
    }
}

/// A URL copied from an address bar, which can hide its scheme; [scheme]
/// (`http`, say) is added back when it does. `None` when it isn't one or is
/// longer than [MAX_MCP_SIGN_IN_CALLBACK].
pub fn pasted_url(value: &str, scheme: &str) -> Option<Url> {
    let pasted = value.trim();
    if pasted.is_empty() || pasted.len() > MAX_MCP_SIGN_IN_CALLBACK {
        return None;
    }
    let has_scheme = pasted.split_once("://").is_some_and(|(scheme, _)| {
        let mut chars = scheme.chars();
        chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    let url = if has_scheme {
        Url::parse(pasted)
    } else {
        Url::parse(&format!("{scheme}://{pasted}"))
    };
    url.ok().filter(|url| url.has_host())
}

/// The pasted address if it answers the sign-in whose authorization page
/// named [redirect_uri] and [state]: the redirect's own origin and path, no
/// credentials or fragment, its one `state`, and one `code` or one `error`.
pub fn oauth_callback_url(value: &str, redirect_uri: &str, state: &str) -> Option<Url> {
    let expected = Url::parse(redirect_uri).ok()?;
    let callback = pasted_url(value, expected.scheme())?;
    let all = |key: &str| -> Vec<String> {
        callback
            .query_pairs()
            .filter(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
            .collect()
    };
    let (states, codes, errors) = (all("state"), all("code"), all("error"));
    let answered = (codes.len() == 1 && !codes[0].is_empty() && errors.is_empty())
        || (errors.len() == 1 && !errors[0].is_empty() && codes.is_empty());
    (callback.origin() == expected.origin()
        && callback.path() == expected.path()
        && callback.username().is_empty()
        && callback.password().is_none()
        && callback.fragment().is_none()
        && states.len() == 1
        && states[0] == state
        && answered)
        .then_some(callback)
}

/// Whether [url] names this machine: `localhost` or a loopback address.
pub fn is_loopback_url(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REDIRECT: &str = "http://127.0.0.1:4567/callback";

    #[test]
    fn an_address_bar_without_its_scheme_reads_as_http() {
        let url = pasted_url(" 127.0.0.1:4567/callback?code=c ", "http").unwrap();
        assert_eq!(url.as_str(), "http://127.0.0.1:4567/callback?code=c");
        assert_eq!(
            pasted_url("https://a.example/x", "http").unwrap().scheme(),
            "https"
        );
        assert!(pasted_url("", "http").is_none());
        assert!(pasted_url("not an address", "http").is_none());
        let long = format!("a.example/{}", "x".repeat(MAX_MCP_SIGN_IN_CALLBACK));
        assert!(pasted_url(&long, "http").is_none());
    }

    #[test]
    fn a_callback_must_answer_this_sign_in() {
        let ok = |value: &str| oauth_callback_url(value, REDIRECT, "s1").is_some();
        assert!(ok("http://127.0.0.1:4567/callback?code=c&state=s1"));
        assert!(ok("127.0.0.1:4567/callback?state=s1&error=access_denied"));
        assert!(!ok("http://127.0.0.1:4567/callback?code=c&state=other"));
        assert!(!ok("http://127.0.0.1:4568/callback?code=c&state=s1"));
        assert!(!ok("http://127.0.0.1:4567/elsewhere?code=c&state=s1"));
        assert!(!ok("http://127.0.0.1:4567/callback?state=s1"));
        assert!(!ok("http://127.0.0.1:4567/callback?code=c&code=d&state=s1"));
        assert!(!ok(
            "http://127.0.0.1:4567/callback?code=c&error=e&state=s1"
        ));
        assert!(!ok(
            "http://127.0.0.1:4567/callback?code=c&state=s1&state=s1"
        ));
        assert!(!ok("http://u:p@127.0.0.1:4567/callback?code=c&state=s1"));
        assert!(!ok("http://127.0.0.1:4567/callback?code=c&state=s1#frag"));
    }

    #[test]
    fn only_this_machine_is_loopback() {
        let loopback = |value: &str| is_loopback_url(&Url::parse(value).unwrap());
        assert!(loopback("http://127.0.0.1:1/"));
        assert!(loopback("http://LOCALHOST:1/"));
        assert!(loopback("http://[::1]:1/"));
        assert!(!loopback("https://callback.example/"));
    }

    #[test]
    fn only_a_bad_address_keeps_the_sign_in_waiting() {
        assert!(McpSignInFailure::WrongAddress.keeps_sign_in());
        assert!(McpSignInFailure::NotAccepted.keeps_sign_in());
        assert!(!McpSignInFailure::Rejected.keeps_sign_in());
        assert!(!McpSignInFailure::NotPending.keeps_sign_in());
    }
}
