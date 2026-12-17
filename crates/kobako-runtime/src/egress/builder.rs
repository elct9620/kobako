//! An entry built in code, adding its own endpoints, header rewrites,
//! credentials, and policies to one given beside it.

use std::sync::Arc;

use super::{Connection, Credential, Endpoint, Entry, HeaderRewrite, Name, Policies, Request};
use crate::policy::Policy;

/// An entry whose endpoints, header rewrites, credentials, and policies are
/// the given entry's, then its own; `Builder::default()` is given none, as a
/// Ruby block alone.
#[derive(Default)]
pub struct Builder {
    entry: Option<Arc<dyn Entry>>,
    endpoints: Vec<Endpoint>,
    resolve: Vec<Arc<dyn for<'a> Policy<Name<'a>>>>,
    connect: Vec<Arc<dyn for<'a> Policy<Connection<'a>>>>,
    request: Vec<Arc<dyn for<'a> Policy<Request<'a>>>>,
    headers: Vec<Arc<dyn HeaderRewrite>>,
    credentials: Vec<Arc<dyn Credential>>,
}

impl Builder {
    /// A builder adding to `entry`.
    pub fn new(entry: Arc<dyn Entry>) -> Self {
        Self {
            entry: Some(entry),
            ..Self::default()
        }
    }

    /// Let the guest reach `endpoint` too.
    pub fn endpoint(&mut self, endpoint: Endpoint) -> &mut Self {
        self.endpoints.push(endpoint);
        self
    }

    /// Judge each lookup with `policy` too; any refusal wins.
    pub fn resolve_policy(&mut self, policy: impl for<'a> Policy<Name<'a>> + 'static) -> &mut Self {
        self.resolve.push(Arc::new(policy));
        self
    }

    /// Rewrite the headers of requests bound to this entry's endpoints with
    /// `rewrite` too.
    pub fn rewrite(&mut self, rewrite: Arc<dyn HeaderRewrite>) -> &mut Self {
        self.headers.push(rewrite);
        self
    }

    /// Set `credential`'s headers on requests bound to this entry's
    /// endpoints too.
    pub fn credential(&mut self, credential: Arc<dyn Credential>) -> &mut Self {
        self.credentials.push(credential);
        self
    }

    /// Judge each HTTP request with `policy` too; any refusal wins.
    pub fn request_policy(
        &mut self,
        policy: impl for<'a> Policy<Request<'a>> + 'static,
    ) -> &mut Self {
        self.request.push(Arc::new(policy));
        self
    }

    /// Judge each connect with `policy` too; any refusal wins.
    pub fn connect_policy(
        &mut self,
        policy: impl for<'a> Policy<Connection<'a>> + 'static,
    ) -> &mut Self {
        self.connect.push(Arc::new(policy));
        self
    }
}

impl Entry for Builder {
    fn headers(&self) -> Vec<Arc<dyn HeaderRewrite>> {
        let mut headers = self
            .entry
            .as_ref()
            .map_or_else(Vec::new, |entry| entry.headers());
        headers.extend(self.headers.iter().cloned());
        headers
    }

    fn credentials(&self) -> Vec<Arc<dyn Credential>> {
        let mut credentials = self
            .entry
            .as_ref()
            .map_or_else(Vec::new, |entry| entry.credentials());
        credentials.extend(self.credentials.iter().cloned());
        credentials
    }

    fn endpoints(&self) -> Vec<Endpoint> {
        let mut endpoints = self
            .entry
            .as_ref()
            .map_or_else(Vec::new, |entry| entry.endpoints());
        endpoints.extend(self.endpoints.iter().cloned());
        endpoints
    }

    fn policies(&self) -> Policies {
        let base = self
            .entry
            .as_ref()
            .map(|entry| entry.policies())
            .unwrap_or_default();
        let resolve = base
            .resolve
            .into_iter()
            .chain(self.resolve.iter().cloned())
            .collect::<Vec<_>>();
        let connect = base
            .connect
            .into_iter()
            .chain(self.connect.iter().cloned())
            .collect::<Vec<_>>();
        let mut policies = Policies::default();
        if !resolve.is_empty() {
            policies = policies.with_resolve_policy(Arc::new(move |name: &Name<'_>| {
                resolve.iter().all(|policy| policy.allows(name))
            }));
        }
        if !connect.is_empty() {
            policies =
                policies.with_connect_policy(Arc::new(move |connection: &Connection<'_>| {
                    connect.iter().all(|policy| policy.allows(connection))
                }));
        }
        let request = base
            .request
            .into_iter()
            .chain(self.request.iter().cloned())
            .collect::<Vec<_>>();
        if !request.is_empty() {
            policies = policies.with_request_policy(Arc::new(move |sent: &Request<'_>| {
                request.iter().all(|policy| policy.allows(sent))
            }));
        }
        policies
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::egress::Protocol;

    struct RefusesPort22;

    impl Entry for RefusesPort22 {
        fn endpoints(&self) -> Vec<Endpoint> {
            vec![Endpoint::new("api.example.com", 443).unwrap()]
        }

        fn policies(&self) -> Policies {
            Policies::default().with_connect_policy(Arc::new(|connection: &Connection<'_>| {
                connection.port != 22
            }))
        }
    }

    // @behavior NW-020
    #[test]
    fn a_builder_adds_its_endpoints_and_policies_to_the_given_entry() {
        let mut net = Builder::new(Arc::new(RefusesPort22));
        net.endpoint(Endpoint::new("cache.internal", 6379).unwrap())
            .connect_policy(|connection: &Connection<'_>| connection.host != "10.0.0.9");
        let hosts = net
            .endpoints()
            .into_iter()
            .map(|endpoint| endpoint.host)
            .collect::<Vec<_>>();
        let connect = net.policies().connect.expect("a connect policy");
        let allows = |host: &str, port| connect.allows(&Connection::new(host, port, Protocol::Tcp));
        assert_eq!(
            (
                hosts,
                allows("10.0.0.1", 80),
                allows("10.0.0.1", 22),
                allows("10.0.0.9", 80)
            ),
            (
                vec!["api.example.com".to_string(), "cache.internal".to_string()],
                true,
                false,
                false
            ),
            "Builder::new must answer the given entry's endpoints then its own, and refuse what \
             either's connect policy refuses"
        );
    }
}
