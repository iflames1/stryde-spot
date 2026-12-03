//! The human provider: a person decides.
//!
//! It exists so that everything a provider cannot check has somewhere to go, and
//! so that the engine has one shape regardless. It never returns a settled result
//! on its own: a contribution that needs a person is `inconclusive`, which the
//! policy turns into `manual_review`.
//!
//! This is the provider Phase 2 shipped as a stub. What changed in Phase 3 is that
//! it now coexists with providers that *can* decide, so the interesting question
//! became whether a Stryde can mix them. It can, and the combination is what makes
//! "a provider must pass first, then a person decides" expressible.

use serde_json::json;

use crate::domain::{RequirementMode, VerificationFailure, VerificationProvider};
use crate::modules::verification::{
    Evidence, Outcome, Requirement, VerificationContext, VerificationProvider as Provider,
};

pub struct HumanProvider;

#[async_trait::async_trait]
impl Provider for HumanProvider {
    fn provider(&self) -> VerificationProvider {
        VerificationProvider::Human
    }

    fn supports(&self, method: &str) -> bool {
        method == "manual_approval"
    }

    fn is_manual(&self) -> bool {
        true
    }

    async fn verify(
        &self,
        _ctx: &VerificationContext<'_>,
        requirement: &Requirement,
        evidence: &[Evidence],
    ) -> Outcome {
        // Evidence that was offered against this requirement is recorded in the
        // detail, so a reviewer sees it beside the condition it was meant to
        // satisfy rather than having to match them up.
        let offered: Vec<serde_json::Value> = evidence
            .iter()
            .filter(|piece| {
                piece.requirement_id.is_none() || piece.requirement_id == Some(requirement.id)
            })
            .map(|piece| {
                json!({
                    "id": piece.id,
                    "kind": piece.kind,
                    "uri": piece.uri,
                })
            })
            .collect();

        let reason = match requirement.mode {
            // A requirement that a person decided should be judged is *waiting* on
            // one, not inconclusive: inconclusive reads as "we could not tell",
            // and this is "nobody has looked yet".
            RequirementMode::Manual => {
                "This is checked by a person, so it will be reviewed rather than verified automatically."
            }
            // Hybrid: a provider had to pass first. Reaching here means it did.
            RequirementMode::Hybrid => "The automatic check passed. A person will confirm it.",
            RequirementMode::Automatic => "This condition is checked by a person.",
        };

        Outcome::inconclusive(
            // Not a failure of anything: a person simply has not decided yet.
            VerificationFailure::Permanent,
            reason,
        )
        .with_detail(json!({ "evidence": offered }))
    }
}

/// A small extension so the human provider can attach its detail to an
/// inconclusive outcome, which is otherwise built for provider problems.
impl Outcome {
    fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.detail = detail;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::EvidenceKind;

    fn requirement(mode: RequirementMode) -> Requirement {
        Requirement {
            id: uuid::Uuid::now_v7(),
            provider: VerificationProvider::Human,
            method: "manual_approval".to_string(),
            params: json!({ "expectation": "a link to the deployed page" }),
            is_required: true,
            mode,
        }
    }

    fn context_without_network() -> reqwest::Client {
        reqwest::Client::new()
    }

    #[tokio::test]
    async fn a_person_never_settles_a_condition_by_itself() {
        let ctx = VerificationContext {
            http: &context_without_network(),
            access_token: None,
            account_handle: None,
            now: chrono::Utc::now(),
        };

        for mode in [
            RequirementMode::Manual,
            RequirementMode::Hybrid,
            RequirementMode::Automatic,
        ] {
            let outcome = HumanProvider.verify(&ctx, &requirement(mode), &[]).await;

            assert_ne!(
                outcome.status,
                crate::domain::VerificationStatus::Passed,
                "a manual condition must not pass on its own"
            );
            assert_ne!(
                outcome.status,
                crate::domain::VerificationStatus::Failed,
                "nobody has looked yet, so nothing has failed"
            );
        }
    }

    #[tokio::test]
    async fn a_manual_condition_routes_to_a_person_rather_than_reading_as_unanswerable() {
        let ctx = VerificationContext {
            http: &context_without_network(),
            access_token: None,
            account_handle: None,
            now: chrono::Utc::now(),
        };

        let outcome = HumanProvider
            .verify(&ctx, &requirement(RequirementMode::Manual), &[])
            .await;

        let reason = outcome.reason.unwrap();
        assert!(
            reason.contains("reviewed"),
            "the wording has to promise a person, not a failure: {reason}"
        );
    }

    #[tokio::test]
    async fn evidence_offered_against_the_condition_is_recorded_with_it() {
        let requirement = requirement(RequirementMode::Manual);

        let evidence = vec![Evidence {
            id: uuid::Uuid::now_v7(),
            requirement_id: Some(requirement.id),
            kind: EvidenceKind::Url,
            uri: Some("https://example.com/deployed".to_string()),
            payload: json!({}),
        }];

        let ctx = VerificationContext {
            http: &context_without_network(),
            access_token: None,
            account_handle: None,
            now: chrono::Utc::now(),
        };

        let outcome = HumanProvider.verify(&ctx, &requirement, &evidence).await;

        assert_eq!(
            outcome.detail["evidence"][0]["uri"],
            "https://example.com/deployed"
        );
    }

    #[tokio::test]
    async fn evidence_offered_against_a_different_condition_is_not_attributed_to_this_one() {
        let requirement = requirement(RequirementMode::Manual);

        let evidence = vec![Evidence {
            id: uuid::Uuid::now_v7(),
            requirement_id: Some(uuid::Uuid::now_v7()),
            kind: EvidenceKind::Url,
            uri: Some("https://example.com/other".to_string()),
            payload: json!({}),
        }];

        let ctx = VerificationContext {
            http: &context_without_network(),
            access_token: None,
            account_handle: None,
            now: chrono::Utc::now(),
        };

        let outcome = HumanProvider.verify(&ctx, &requirement, &evidence).await;

        assert_eq!(outcome.detail["evidence"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn only_manual_approval_is_supported() {
        assert!(HumanProvider.supports("manual_approval"));
        assert!(!HumanProvider.supports("pr_merged"));
    }

    #[test]
    fn a_human_requirement_needs_no_connected_account() {
        // Read from the catalog, which is the single source for this.
        assert!(
            crate::modules::verification::requires_connection(
                VerificationProvider::Human,
                "manual_approval"
            )
            .is_none()
        );
        assert!(
            crate::modules::verification::requires_connection(
                VerificationProvider::Github,
                "pr_merged"
            )
            .is_some()
        );
    }
}
