use url::{Origin, Url};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationDecision {
    Allow,
    OpenExternal(String),
    Block,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewWindowAction {
    OpenExternal(String),
    Deny,
}

#[derive(Debug, Clone)]
pub struct NavigationPolicy {
    allowed_origin: Origin,
}

impl NavigationPolicy {
    pub fn from_ready_url(ready_url: &str) -> Result<Self, String> {
        let parsed = Url::parse(ready_url)
            .map_err(|err| format!("Invalid ready URL '{ready_url}': {err}"))?;
        let origin = parsed.origin();
        if !origin.is_tuple() {
            return Err(format!("Ready URL must have a tuple origin: '{ready_url}'"));
        }
        Ok(Self {
            allowed_origin: origin,
        })
    }

    pub fn origin_string(&self) -> String {
        self.allowed_origin.ascii_serialization()
    }

    pub fn evaluate(&self, target: &Url) -> NavigationDecision {
        if target.origin() == self.allowed_origin {
            return NavigationDecision::Allow;
        }
        match target.scheme() {
            "http" | "https" => NavigationDecision::OpenExternal(target.to_string()),
            _ => NavigationDecision::Block,
        }
    }

    pub fn evaluate_new_window(&self, target: &Url) -> NewWindowAction {
        match self.evaluate(target) {
            NavigationDecision::OpenExternal(url) => NewWindowAction::OpenExternal(url),
            NavigationDecision::Allow | NavigationDecision::Block => NewWindowAction::Deny,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_exact_ready_origin() {
        let policy = NavigationPolicy::from_ready_url("http://127.0.0.1:18421/static/").unwrap();
        assert_eq!(policy.origin_string(), "http://127.0.0.1:18421");

        assert_eq!(
            policy.evaluate(&Url::parse("http://127.0.0.1:18421/static/index.html").unwrap()),
            NavigationDecision::Allow
        );
        assert_eq!(
            policy.evaluate(&Url::parse("http://127.0.0.1:18421/channels/1?tab=files").unwrap()),
            NavigationDecision::Allow
        );
        assert_eq!(
            policy.evaluate(&Url::parse("http://127.0.0.1:9999/static/").unwrap()),
            NavigationDecision::OpenExternal("http://127.0.0.1:9999/static/".to_string())
        );
        assert_eq!(
            policy.evaluate(&Url::parse("http://localhost:18421/static/").unwrap()),
            NavigationDecision::OpenExternal("http://localhost:18421/static/".to_string())
        );
        assert_eq!(
            policy.evaluate(&Url::parse("https://example.com/docs").unwrap()),
            NavigationDecision::OpenExternal("https://example.com/docs".to_string())
        );
        assert_eq!(
            policy.evaluate(&Url::parse("javascript:alert(1)").unwrap()),
            NavigationDecision::Block
        );
        assert_eq!(
            policy.evaluate(&Url::parse("file:///C:/Windows/win.ini").unwrap()),
            NavigationDecision::Block
        );
    }

    #[test]
    fn routes_only_external_http_new_windows_to_system_browser() {
        let policy = NavigationPolicy::from_ready_url("http://127.0.0.1:18421/static/").unwrap();

        assert_eq!(
            policy.evaluate_new_window(&Url::parse("https://github.com/leoninew/conflua").unwrap()),
            NewWindowAction::OpenExternal("https://github.com/leoninew/conflua".to_string())
        );
        assert_eq!(
            policy.evaluate_new_window(&Url::parse("http://example.com/help").unwrap()),
            NewWindowAction::OpenExternal("http://example.com/help".to_string())
        );
        assert_eq!(
            policy.evaluate_new_window(&Url::parse("http://127.0.0.1:18421/channels/1").unwrap()),
            NewWindowAction::Deny
        );
        assert_eq!(
            policy.evaluate_new_window(&Url::parse("javascript:alert(1)").unwrap()),
            NewWindowAction::Deny
        );
        assert_eq!(
            policy.evaluate_new_window(&Url::parse("file:///etc/passwd").unwrap()),
            NewWindowAction::Deny
        );
        assert_eq!(
            policy.evaluate_new_window(&Url::parse("mailto:dev@example.com").unwrap()),
            NewWindowAction::Deny
        );
        assert_eq!(
            policy.evaluate_new_window(&Url::parse("data:text/html,<h1>x</h1>").unwrap()),
            NewWindowAction::Deny
        );
    }

    #[test]
    fn rejects_non_tuple_origin() {
        assert!(NavigationPolicy::from_ready_url("about:blank").is_err());
        assert!(NavigationPolicy::from_ready_url("file:///tmp/index.html").is_err());
    }
}
