//! The provider registry.
//!
//! Built once at boot from configuration, so a Stryde that references a provider
//! this deployment cannot use is refused at creation rather than at submission.
//! That ordering matters: refusing at submission would tell a contributor their
//! work cannot be judged *after* they had done it.

use std::collections::HashMap;
use std::sync::Arc;

use crate::domain::VerificationProvider;
use crate::modules::verification::VerificationProvider as Provider;

#[derive(Clone, Default)]
pub struct VerificationRegistry {
    providers: HashMap<VerificationProvider, Arc<dyn Provider>>,
}

impl VerificationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a provider.
    ///
    /// Replaces an existing entry for the same provider, so a test can substitute
    /// one without the registry having to be rebuilt.
    pub fn register(&mut self, provider: Arc<dyn Provider>) -> &mut Self {
        self.providers.insert(provider.provider(), provider);
        self
    }

    pub fn resolve(&self, provider: VerificationProvider) -> Option<&Arc<dyn Provider>> {
        self.providers.get(&provider)
    }

    /// Whether this deployment can check this condition.
    pub fn supports(&self, provider: VerificationProvider, method: &str) -> bool {
        self.resolve(provider)
            .is_some_and(|resolved| resolved.supports(method))
    }

    /// Every provider this deployment can use.
    pub fn providers(&self) -> Vec<VerificationProvider> {
        let mut all: Vec<VerificationProvider> = self.providers.keys().copied().collect();
        all.sort_by_key(|provider| provider.as_str());
        all
    }
}

impl std::fmt::Debug for VerificationRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerificationRegistry")
            .field("providers", &self.providers())
            .finish()
    }
}

/// The registry a deployment boots with.
///
/// GitHub and X are registered unconditionally rather than only when their OAuth
/// client is configured. The two are different questions: whether a *contributor*
/// can connect an account is a deployment decision, while whether a *condition*
/// exists is a fact about this build. Registering conditionally would make the
/// same Stryde valid on one deployment and invalid on another, and would refuse a
/// requirement that is already attached to published work.
pub fn default_registry() -> VerificationRegistry {
    let mut registry = VerificationRegistry::new();

    registry
        .register(Arc::new(
            crate::modules::verification::github::GithubProvider,
        ))
        .register(Arc::new(crate::modules::verification::x::XProvider))
        .register(Arc::new(crate::modules::verification::human::HumanProvider));

    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_registry_covers_every_condition_in_the_catalog() {
        let registry = default_registry();

        for condition in crate::modules::verification::params::catalog() {
            assert!(
                registry.supports(condition.provider, condition.method),
                "the catalog offers {} {} but no provider implements it",
                condition.provider,
                condition.method
            );
        }
    }

    #[test]
    fn an_unregistered_provider_is_absent_rather_than_a_panic() {
        let registry = VerificationRegistry::new();

        assert!(registry.resolve(VerificationProvider::Github).is_none());
        assert!(!registry.supports(VerificationProvider::Github, "pr_merged"));
        assert!(registry.providers().is_empty());
    }

    #[test]
    fn an_unimplemented_method_on_a_registered_provider_is_refused() {
        let registry = default_registry();

        assert!(registry.supports(VerificationProvider::Github, "pr_merged"));
        assert!(
            !registry.supports(VerificationProvider::Github, "star_repo"),
            "a method nothing implements must not be offered"
        );
    }

    #[test]
    fn provider_listing_is_stable() {
        // Sorted, so a startup log does not depend on hash iteration order.
        assert_eq!(
            default_registry().providers(),
            default_registry().providers()
        );
    }
}
