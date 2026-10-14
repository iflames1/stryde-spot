# StrydeSpot Product Requirements Document (PRD)

**Status:** MVP specification  
**Product:** StrydeSpot  
**Tagline:** The place where ecosystem work gets discovered, funded, and completed.  
**Purpose:** Define the initial product scope, user journeys, business rules, and acceptance criteria for implementation.

---

## 1. Product overview

StrydeSpot connects organizations that need work done with contributors who can complete it. Organizations publish paid opportunities called **Strydes**. Contributors discover Strydes, apply or claim work according to the participation mode, submit evidence, and receive rewards after the work is verified and approved.

The first release is a **testnet-only, paid-Stryde MVP**. It establishes an end-to-end flow for organization creation, Stryde publishing, participant selection, work submission, verification, and reward settlement.

**Product principle:** Make it easy to understand what work is required, how success will be evaluated, how much it pays, and when payment happens. Keep financial state and work-review state explicit and auditable.

## 2. Goals

1. Let a user create and manage an organization.
2. Require a refundable organization deposit to discourage spam organizations.
3. Let organizations create, fund, publish, manage, and close paid Strydes.
4. Let contributors discover Strydes, apply or claim work, submit evidence, and track outcomes.
5. Support human review and automated verification where reliable integrations are available.
6. Distribute rewards safely through the testnet contract and prevent duplicate or unauthorized payouts.
7. Provide clear records of funding, fees, decisions, submissions, and payouts.
8. Keep the architecture ready for future networks and token support without exposing that complexity in the MVP UI.

## 3. Non-goals for the MVP

Explicitly out of scope for the first release:

- Mainnet or real-money settlement.
- Multi-chain selection or cross-chain Strydes.
- External AI-agent APIs, agent-authenticated task execution, or third-party autonomous agents.
- Fully autonomous AI with unrestricted authority to select winners or release funds.
- Unrestricted smart-contract administration or arbitrary platform-wallet transfers.
- Advanced organization billing, subscriptions, or multiple organizations created by the same user.
- Public private-Stryde invitation links.
- Complex contributor reputation/ranking systems unless needed for a core workflow.
- A formal arbitration marketplace. Basic cancellation and review handling are still required.

## 4. Users and roles

### User
A registered account holder. A user may create one organization and may join other organizations as a member if the platform supports membership. The one-organization limit applies to **creating/owning an organization**, not membership in other organizations.

### Organization owner
The user who creates the organization. The owner manages organization settings, membership, Strydes, funding, and closure. The owner cannot bypass outstanding Stryde commitments by closing the organization.

### Organization member
An authorized member of an organization. Membership and permissions determine access to private Strydes and organization management actions.

### Contributor
A user who discovers Strydes, applies or claims work, submits evidence, and receives rewards.

### Reviewer
An organization member authorized to review submissions and record decisions. Owner-only review is acceptable for the first iteration, but the data model should allow reviewer permissions later.

### Platform administrator
A trusted platform role for operational support, policy enforcement, and narrowly scoped contract administration. Sensitive actions must be permissioned and audited.

## 5. Core product model

**User → Organization → Project → Stryde → Participation → Submission → Review/Verification → Reward settlement**

- **User:** identity and account settings.
- **Organization:** team and funding boundary; one created organization per user.
- **Project:** a named initiative within an organization.
- **Stryde:** a paid task or opportunity.
- **Participation:** an application or accepted claim by a contributor.
- **Submission:** evidence that assigned work has been completed.
- **Review/Verification:** checks and human decision-making on the submission.
- **Reward settlement:** on-chain payment process and recorded outcome.

Keep these records and their state machines distinct. A Stryde being complete, a submission being approved, and a reward being paid are different states.

## 6. Confirmed business rules

### 6.1 Organization creation and deposit

- Organization creation requires a **$10 refundable deposit**.
- The deposit is collected **during organization creation**, not when the user first funds a Stryde.
- The organization must not become active until the deposit transaction is confirmed.
- The deposit is held separately from Stryde budgets and platform fees.
- One deposit is required per organization, not per Stryde.
- A user can create at most one organization.
- Closing an organization refunds the deposit after active Strydes, outstanding submissions, pending payouts, and other financial obligations are resolved.
- Closure must not be usable to abandon commitments or avoid paying approved rewards.
- If organization creation fails after the deposit transaction, safely reconcile the transaction and allow recovery without charging the user twice.
- Deposit statuses should include `required`, `pending`, `held`, `refund_pending`, `refunded`, and `refund_failed`.

**Implementation note:** The deposit may use an on-chain escrow/contract mechanism or another auditable mechanism supported by the selected testnet. The implementation must preserve the refund guarantee and must not silently treat the deposit as revenue.

### 6.2 Stryde funding and creator fee

- All Strydes in the MVP are paid and testnet-only.
- Minimum Stryde reward budget: **$10**.
- Creator fee: **5% of the reward budget**, added on top.
- The contributor reward budget is not reduced by the fee.
- Example: $1,000 reward budget + $50 fee = $1,050 required for the Stryde.
- Example: $10 reward budget + $0.50 fee = $10.50 required.
- The organization deposit is separate. A new organization creator funding a $1,000 Stryde needs $1,060 in total: $10 deposit and $1,050 Stryde funding.
- **Recommended MVP rule:** Strydes must be fully funded before publication.
- Funding must be confirmed before the Stryde becomes publishable. A submitted transaction is not a confirmed transaction.
- Store reward budget, fee, total funded amount, token identifier, network identifier, and transaction references separately.
- Fee rounding must be deterministic across frontend, backend, and contract. Use token base units and avoid floating-point arithmetic for financial calculations.

### 6.3 Currency, test token, and network

- The initial asset is a custom mintable **test USDT** on the selected testnet.
- In ordinary UI copy, show the currency symbol as `$` for simplicity.
- Backend and contract data must identify the exact token contract/address and network/chain. Never use `$` as an internal currency identifier.
- Clearly label the product and transaction flow as testnet. Do not imply test USDT has real-world value.
- Target testnet, token decimals, token address, and contract address must be deployment configuration, not hard-coded assumptions in business logic.
- Provide a test faucet that can grant eligible users **$1,000 test USDT** to test the product.
- Faucet claims must be rate-limited and idempotent, with eligibility controls to reduce abuse. The grant is separate from the refundable organization deposit and Stryde funds.
- Faucet timing and eligibility must be explicit. Do not grant unlimited funds on repeated account creation.

### 6.4 Slugs and identifiers

- Organization slug is generated from its name, e.g. `Stacks Wars` → `stacks-wars`.
- Organization slugs are globally unique. If taken, explain the conflict and ask the user to choose another name or slug.
- Project slug is generated from its name and is unique only within its organization. Different organizations may use the same project slug.
- Stryde slug is a generated unique 8-character identifier.
- Enforce uniqueness in the database. Retry safely if a generated identifier collides.
- Slugs are stable identifiers. Rename behavior should be explicit rather than silently changing URLs.

### 6.5 Private Strydes

- Private Strydes are accessible only to authenticated members of the owning organization.
- No private-Stryde invitation links in the MVP.
- Private Strydes must not leak in public discovery, search results, public API responses, or unauthenticated detail pages.
- Enforce authorization server-side on every read and write, not only by hiding frontend elements.
- Viewing permissions and participation/review permissions should be checked separately.
- Public Strydes can be discovered by users allowed by platform access rules.

### 6.6 Contract administration and security

- Contract operations requiring platform authority must only accept calls from a configured platform admin wallet controlled by the server.
- This authority is **not** permission to move arbitrary user funds. Contract methods must be narrowly scoped to documented operations such as payout execution, deposit refund, pausing, or admin rotation.
- The contract must validate caller, Stryde/escrow state, available funded amount, recipient, amount, and replay/double-payment protection.
- Each payout must be tied to a unique Stryde/assignment/payment reference and cannot be paid twice.
- Admin changes and sensitive actions must emit events and be recorded by the backend.
- The platform wallet key must be held in a secret-management system and never exposed to frontend code, logs, source control, or API responses.
- Provide a pause/emergency control for relevant settlement operations.
- Support admin-wallet rotation without redeploying solely for key rotation.
- Support contract versioning and an explicit registry/configuration so the platform can switch to a new deployment.
- **Key rotation and contract migration differ:** key rotation changes the authorized wallet; migration changes the contract deployment and potentially the data/settlement path. Both need explicit procedures.
- A server-controlled wallet may be acceptable for testnet, but unrestricted hot-wallet authority is not. Production should consider multisig or more tightly scoped roles.

## 7. Authentication and account

### Requirements

- Support the authentication methods already implemented or selected for the project, such as email/password, Google OAuth, and wallet-based sign-in where available.
- A single user identity should be able to link supported sign-in methods without accidentally creating duplicate accounts.
- Verify account ownership before linking a new authentication method.
- Enforce one created organization per user with a database-level constraint or equivalent transactional protection, not only a frontend check.
- Users may belong to multiple organizations if membership is supported, while creating/owning only one.
- Provide clear errors for expired sessions, duplicate identities, and unauthorized actions.

### Acceptance criteria

- A user who already owns an organization cannot create another.
- Concurrent organization-creation requests cannot create two organizations.
- Retrying an authentication or creation request does not duplicate records or charges.

## 8. Organization management

### Organization creation flow

1. User selects **Create organization**.
2. User enters organization name and required profile information.
3. System generates the slug and checks global uniqueness.
4. System checks that the user has not already created an organization.
5. UI explains the $10 refundable deposit and conditions for refund on closure.
6. User confirms and initiates the deposit transaction.
7. Backend verifies the transaction on the configured network.
8. Organization is created/activated only after confirmation and validation.
9. User lands on the organization dashboard.

If payment is pending, show a pending state and allow status refresh/reconciliation. Do not ask the user to pay again while the first transaction may still confirm.

### Organization dashboard

Show:

- Organization name, slug, and status.
- Deposit status and amount.
- Projects and Strydes.
- Stryde funding and payout summaries.
- Outstanding reviews and pending obligations.
- Membership and role management, if enabled.
- Organization settings and closure flow.

### Organization closure flow

1. Owner requests closure.
2. System checks active Strydes, open applications/assignments, submissions under review, pending payouts, and unresolved funding operations.
3. If obligations remain, explain what must be resolved before closure.
4. Once eligible, owner confirms closure.
5. System closes or archives the organization and initiates the $10 deposit refund.
6. Refund remains `refund_pending` until confirmed, then becomes `refunded`.
7. If the refund fails, expose the failure and provide safe retry/reconciliation.

Retain the organization record and audit history after closure. Do not delete financial records.

## 9. Projects

Projects group related Strydes within an organization.

### Project creation

- Project name and description are required.
- Slug is generated from the project name.
- Slug uniqueness is scoped to the organization.
- Project must belong to the current organization.
- Project visibility does not override Stryde visibility; each Stryde's visibility and authorization are enforced independently.

### Project management

- List associated Strydes and statuses.
- Allow authorized members to update project details.
- Prevent deletion if it would orphan financial or participation records; archive instead when records exist.
- Show project activity and summary metrics where useful.

## 10. Stryde creation and publication

### Stryde fields

A Stryde should support:

- Title.
- Short summary.
- Full description and task instructions.
- Parent organization and project.
- Visibility: public or private.
- Participation mode: application-based or first-come claim.
- Reward budget and currency display.
- Capacity: one winner or multiple participants, where supported.
- Eligibility requirements.
- Start/end dates or deadline, if applicable.
- Submission requirements and accepted evidence.
- Verification method: manual review, supported integration, or combination.
- Review instructions and acceptance criteria.
- Cancellation/refund policy.
- Status and audit history.

Do not expose unsupported verification options. An integration should only be selectable if configured and functional.

### Participation modes

**Application-based**
- Contributors submit applications.
- Organization reviews applications and selects participant(s).
- Selected participants receive assignments and may begin work.
- Unselected applicants receive a clear status.

**First-come claim**
- A contributor claims an available slot.
- Claiming is atomic so two users cannot claim the same final slot.
- If the Stryde is full, closed, or no longer eligible, the claim fails with a clear explanation.
- Define whether a claimed assignment can be released or reassigned.

### Stryde funding and publish flow

1. Authorized organization member creates a draft.
2. Member fills in task, reward, participation, and verification details.
3. System validates the $10 minimum reward budget and computes the 5% fee.
4. Preview shows reward budget, platform fee, total required, testnet status, and visibility.
5. User confirms funding and submits the transaction.
6. Backend validates token, network, amount, destination/contract, and transaction confirmation.
7. Stryde becomes funded.
8. User publishes the Stryde.
9. Public Strydes appear in discovery; private Strydes remain restricted to organization members.

Funding and publishing may be combined in one UX flow, but must remain distinct backend states. Never publish an underfunded Stryde.

### Stryde lifecycle

Recommended lifecycle:

`draft → awaiting_funding → funded → published → in_progress → completed`

Additional exception or terminal states:

- `cancelled`
- `expired`
- `paused`
- `settlement_pending`
- `settlement_failed`
- `closed`

A Stryde may only be marked completed when required assignments/submissions are resolved and payouts are settled or explicitly handled. Keep payout state separate from Stryde state.

## 11. Discovery and Stryde details

### Discovery

- Public published Strydes can be browsed without joining an organization.
- Search and filters should include relevant fields such as project, reward range, participation mode, and deadline when implemented.
- Draft, private, cancelled, expired, and unpublished Strydes must not appear as publicly available work.
- Discovery should clearly label testnet rewards.

### Stryde detail page

Show:

- Title, summary, description, organization, and project.
- Reward budget and testnet status.
- Participation mode and remaining capacity.
- Eligibility and deadline.
- Verification method and acceptance criteria.
- Required evidence.
- Application/claim CTA and current user's participation status.
- Clear reason if the user is ineligible, already participating, or the Stryde is unavailable.

## 12. Applications, claims, and selection

### Application flow

1. Contributor opens a published Stryde.
2. System checks authentication, visibility, eligibility, deadline, capacity, and duplicate participation.
3. Contributor submits an application with any required message or relevant links.
4. Application is stored with a timestamp and status.
5. Contributor can view status and withdraw only when policy allows.

Suggested application statuses:

- `submitted`
- `under_review`
- `selected`
- `rejected`
- `withdrawn`
- `expired`

### Organization application management

Authorized members can:

- View applications and applicant profiles.
- Review application links/evidence.
- Select or reject applicants.
- Record a reason or reviewer note where appropriate.
- See application history and timestamps.

### Winner selection

- Manual selection is the recommended MVP default.
- Backend enforces capacity and selection eligibility transactionally.
- A contributor cannot be selected twice for a single-slot assignment.
- Selection creates an assignment and reserves the corresponding reward amount.
- Selection cannot exceed the funded reward budget.
- Automatic selection or AI recommendations may be added later, but cannot bypass server-side eligibility, capacity, or budget validation.
- If AI assistance is enabled, it should initially recommend or summarize, not independently trigger settlement.

## 13. Assignments and work completion

Once selected or successfully claimed, the contributor receives an assignment.

### Assignment requirements

- Record contributor, Stryde, assigned reward, accepted terms/version, start time, deadline, and status.
- Show instructions and submission requirements.
- Notify the contributor of selection or successful claim.
- Let the contributor submit work before the deadline.
- Define whether reassignment is permitted and how a released assignment's reserved reward is restored.

Suggested assignment statuses:

- `accepted`
- `in_progress`
- `submitted`
- `changes_requested`
- `approved`
- `rejected`
- `cancelled`
- `expired`

Do not use assignment status as a substitute for payment status.

## 14. Submission and evidence

### Submission flow

1. Contributor opens their assignment.
2. Contributor submits required evidence, such as text, URLs, repository references, screenshots, or integration-specific identifiers.
3. Backend validates required fields and acceptable URL formats.
4. Submission is stored with immutable version/history.
5. Reviewer or verification service evaluates it.
6. Contributor sees current review status and feedback.
7. If changes are requested, contributor may submit a new version within the allowed window.
8. Once approved, the reward enters settlement.

### Submission requirements

- Store timestamps and version history.
- Prevent unauthorized users from submitting for another contributor's assignment.
- Validate evidence size, type, URL scheme, and allowed domains where appropriate.
- Treat user-submitted URLs and text as untrusted input.
- Do not overwrite earlier submissions without an audit trail.
- Clearly distinguish `submitted`, `verification_pending`, `changes_requested`, `approved`, and `rejected`.

## 15. Verification and review

The MVP supports human review and only exposes automated verification methods that are implemented and testable.

### Manual review

- An authorized reviewer can approve, reject, or request changes.
- A decision includes timestamp and reviewer identity.
- Feedback is visible to the contributor.
- Review actions are audited.

### Integration-based verification

Initial integrations may include X and GitHub, subject to API access and implementation readiness.

Examples:
- **X:** verify a specified action or post against supported API capabilities and permissions.
- **GitHub:** verify a repository, issue, pull request, branch, or merge event against supported API capabilities and permissions.
- **Custom:** contributor provides evidence and a human reviewer evaluates it.

Do not claim an integration verifies an action if the required API access or reliable signal is unavailable. Integration failures must become explicit retryable/error states, not silent approvals or rejections.

### AI-assisted review

AI may summarize requirements, compare submission evidence against acceptance criteria, and provide a recommendation with reasons.

**Recommended MVP policy: AI is advisory only.** A human reviewer makes the final approval/rejection decision. AI must not hold private credentials, bypass authorization, change funded amounts, or directly authorize payouts.

If automatic review is added later, it needs explicit per-Stryde policy, confidence thresholds, audit logs, fallback to human review, and protection against prompt injection or malicious evidence. An AI result alone must never authorize unrestricted contract calls.

Suggested review statuses:

- `not_started`
- `pending`
- `in_progress`
- `approved`
- `changes_requested`
- `rejected`
- `verification_error`

## 16. Reward accounting and treasury

The system must maintain an auditable view of funds without treating database rows as proof that on-chain funds exist.

### Funding model

- Organization deposit: $10 refundable, tracked separately.
- Stryde reward budget: funds intended for contributors.
- Creator fee: 5% of reward budget, added on top.
- Total Stryde funding: reward budget + creator fee.
- Settlement: approved contributor rewards are paid from the Stryde's funded allocation.
- Unused funds after cancellation/expiry follow a documented policy and contract capabilities.

### Required financial records

Record at minimum:

- Organization deposit and refund records.
- Stryde funding intent and confirmed transaction.
- Reward budget, fee, total, token identifier, and network identifier.
- Reward reservations for selected/claimed assignments.
- Approved reward amount and recipient.
- Settlement transaction, status, and confirmation.
- Refunds, failed attempts, and reconciliation actions.
- Unique idempotency keys for financial operations.

Use integer token base units or a precise decimal library. Never use binary floating-point for token accounting.

### Balance and reservation rules

- Funded reward allocation cannot be overcommitted.
- Selecting a contributor reserves the assigned reward.
- A reservation is released only through a valid state transition, such as cancellation or reassignment.
- A reward cannot be approved for more than the reserved/funded amount.
- A failed payout remains failed/pending and must be reconciled; do not mark it paid merely because a transaction was submitted.
- If a Stryde supports multiple participants, define whether its reward is per participant or a total pool before publication and enforce that model consistently.

## 17. Reward settlement

### Settlement flow

1. Reviewer approves a submission.
2. Backend checks assignment ownership, approved reward, available reservation, and current Stryde/settlement state.
3. Backend creates a unique settlement record.
4. Server-controlled platform wallet requests the permitted contract payout.
5. Contract validates authorization, Stryde/assignment state, recipient, amount, and replay protection.
6. Backend waits for network confirmation and verifies transaction outcome.
7. Settlement becomes `paid` only after required confirmation criteria are met.
8. Contributor and organization dashboards update and a notification is sent.

Suggested settlement statuses:

- `not_eligible`
- `queued`
- `pending`
- `submitted`
- `confirmed`
- `failed`
- `cancelled`
- `refunded` where relevant

### Reliability requirements

- Idempotent payout request handling.
- Unique settlement ID and contract-side replay protection.
- Safe retry/reconciliation for uncertain transaction outcomes.
- Confirmation checks against the configured network.
- Clear error messages that do not expose secrets.
- Audit trail for payout attempts and administrator intervention.
- No second payout if the first transaction confirmed but the response was lost.

## 18. Cancellation, expiry, and exceptional cases

Define and enforce behavior for:

- Creator cancels a draft before funding.
- Creator cancels a funded but unpublished Stryde.
- Creator requests cancellation after publication.
- Stryde expires with no applicants or selected contributor.
- A selected contributor withdraws or misses a deadline.
- A submission is rejected or requires changes.
- A payout transaction fails or remains uncertain.
- An organization owner attempts to close an organization with unresolved commitments.
- A deposit refund fails.
- A funding transaction is submitted but never confirms.
- A user submits duplicate applications or claims.
- Platform admin wallet is rotated or a contract is replaced.

Financially consequential actions must follow a documented policy and be visible to affected users. Do not silently delete funded Strydes, assignments, or financial records.

## 19. Notifications

Provide in-app notifications and, if supported by existing infrastructure, email notifications for:

- Organization created and deposit confirmed.
- Deposit refund initiated, confirmed, or failed.
- Stryde funded and published.
- Application submitted, selected, rejected, or withdrawn.
- Claim succeeded or failed.
- Assignment deadline approaching.
- Submission received.
- Changes requested, submission approved, or rejected.
- Reward settlement pending, confirmed, or failed.
- Stryde cancelled or expired.
- Required action to resolve an outstanding obligation.

Notifications are informational. Authorization must be checked when the user opens a linked resource.

## 20. Platform administration and audit

Admin functionality should provide a control center for operational safety, not unrestricted access to user funds.

### Required capabilities

- Search users, organizations, projects, and Strydes.
- View account and organization status.
- View deposit, funding, review, and payout histories.
- Pause a Stryde or settlement processing where justified.
- Investigate failed transactions and trigger safe reconciliation/retry flows.
- Suspend or restrict abusive accounts and organizations according to platform policy.
- View contract version, configured network, admin wallet address, and settlement health.
- Require a reason for sensitive actions.

### Audit requirements

Record actor, action, target, timestamp, relevant before/after state, and reason for sensitive actions. Never log private keys, access tokens, passwords, or other secrets.

## 21. Security and abuse prevention

- Enforce authorization server-side for every protected action.
- Apply rate limits to account creation, organization creation, faucet claims, applications, submissions, and settlement retries.
- Use database constraints and transactions for uniqueness, one-organization ownership, capacity, and financial invariants.
- Validate incoming data and treat user content as untrusted.
- Protect against duplicate requests, replay, race conditions, and idempotency failures.
- Use CSRF/session protections appropriate to the authentication architecture.
- Keep server secrets out of client bundles and logs.
- Restrict platform-wallet permissions to specific contract operations.
- Emit and monitor contract events for funding, payouts, refunds, pauses, and admin rotation.
- Avoid leaking private Strydes or private organization data through caches, search indexes, logs, and API errors.
- Maintain recovery/reconciliation for transaction timeouts and uncertain outcomes.
- Clearly label all testnet activity and test tokens.

## 22. Data model guidance

Exact table names may follow project conventions, but the domain should represent these entities separately:

- `User`
- `Organization`
- `OrganizationMembership` and role/permission data, if membership is enabled
- `OrganizationDeposit`
- `Project`
- `Stryde`
- `StrydeFunding`
- `Application`
- `Assignment`
- `Submission` and submission versions
- `Review` / `VerificationAttempt`
- `RewardReservation`
- `Settlement` / payout attempt
- `FaucetGrant`
- `Notification`
- `AuditLog`
- `ContractDeployment` or network/contract configuration

Use foreign keys and database constraints for critical relationships. Store transaction IDs, contract/network identifiers, unique operation IDs, and idempotency keys explicitly. Do not model a token balance solely as a mutable database number when the source of truth is an on-chain contract.

## 23. Observability and operational readiness

- Log state transitions for funding, deposit, application selection, review, and settlement.
- Track pending transactions and transactions that exceed expected confirmation time.
- Expose operational metrics for failed funding, payout retries, failed refunds, verification errors, and faucet abuse.
- Make background jobs retryable and idempotent.
- Alert operators to settlement failures and stuck financial states.
- Provide reconciliation comparing local records to confirmed on-chain events.
- Avoid logging sensitive personal data or secrets.

## 24. MVP acceptance criteria

### Organization

- [ ] A new user can create one organization after paying the $10 refundable deposit.
- [ ] Organization is not activated before deposit confirmation.
- [ ] User cannot create a second organization.
- [ ] Concurrent/retried requests cannot create duplicate organizations or charge the deposit twice.
- [ ] Organization slug is globally unique.
- [ ] Closure is blocked while financial or work obligations remain.
- [ ] After obligations are resolved, closure initiates and confirms the $10 deposit refund.

### Projects and Strydes

- [ ] An organization can create a project with an organization-scoped unique slug.
- [ ] A Stryde receives a unique 8-character identifier.
- [ ] Creator can create a paid Stryde with a minimum $10 reward budget.
- [ ] The 5% creator fee is added on top of the reward budget.
- [ ] A Stryde cannot be published before funding is confirmed.
- [ ] Public Strydes are discoverable; private Strydes are visible only to authorized organization members.
- [ ] Private Strydes are not exposed through unauthorized API requests.

### Participation and review

- [ ] A contributor can apply to an application-based Stryde.
- [ ] An eligible contributor can claim an available first-come slot if that mode is enabled.
- [ ] Duplicate participation and over-capacity selection are prevented.
- [ ] Organization members can select applicants and see application statuses.
- [ ] A selected contributor can submit required evidence.
- [ ] Review decisions and changes requested are recorded and visible.
- [ ] Integration failures do not silently approve or reject work.
- [ ] AI, if included in MVP, is advisory and cannot trigger payout directly.

### Settlement

- [ ] An approved reward can be paid to the intended contributor on the configured testnet.
- [ ] Unauthorized contract callers are rejected.
- [ ] Payouts cannot be duplicated through retries or replayed requests.
- [ ] A reward is marked paid only after confirmation.
- [ ] Failed or uncertain transactions can be reconciled safely.
- [ ] Platform fee, contributor reward, deposit, and refund are recorded separately.

### Testnet and operations

- [ ] UI clearly identifies the testnet environment.
- [ ] UI displays `$` while backend records exact token and network.
- [ ] Eligible users can receive a controlled $1,000 test USDT faucet grant.
- [ ] Faucet grants cannot be repeatedly claimed without authorization.
- [ ] Contract version and admin-wallet configuration can be changed through a controlled process.
- [ ] Sensitive admin actions are audited.

## 25. Recommended implementation phases

### Phase 0: Confirm environment and financial invariants

- Confirm target testnet and token standard.
- Define test USDT token address, decimals, faucet behavior, and deployment configuration.
- Define contract methods and permissions for deposits, funding, payouts, refunds, pause, and admin rotation.
- Document cancellation/refund rules and confirmation criteria.
- Confirm fee rounding and multi-participant reward semantics.

### Phase 1: Organization and project foundations

- Review the existing organization-creation implementation.
- Add or verify the $10 deposit lifecycle and server-side confirmation.
- Enforce one created organization per user.
- Verify organization/project slug uniqueness rules.
- Add deposit status, closure checks, and refund handling.
- Build project CRUD and membership/authorization as needed.

### Phase 2: Stryde creation, funding, and discovery

- Implement Stryde fields, visibility, participation mode, and lifecycle.
- Implement reward budget + 5% fee calculations.
- Integrate test USDT funding and transaction reconciliation.
- Enforce fully funded before publishing.
- Build public discovery, Stryde details, and private Stryde access controls.

### Phase 3: Applications, assignments, submissions, and review

- Implement applications and first-come claims.
- Implement manual applicant selection and atomic capacity enforcement.
- Implement assignments and evidence submission.
- Implement human review, change requests, and decision history.
- Add supported X/GitHub verification only when API access and criteria are validated.
- If AI review is included, start with advisory-only recommendations.

### Phase 4: Settlement, refunds, and operational controls

- Implement reward reservations and settlement records.
- Integrate contract payouts and idempotent retries.
- Implement cancellation/expiry handling and organization deposit refunds.
- Implement admin audit and safe reconciliation tools.
- Implement contract version configuration and admin-wallet rotation.
- Add monitoring for stuck or failed transactions.

### Phase 5: Testnet pilot and hardening

- Run end-to-end tests for happy paths and failure paths.
- Test concurrent claims, duplicate submissions, repeated funding, and payout retries.
- Verify unauthorized contract calls and private-data access are rejected.
- Reconcile database state against contract events.
- Validate faucet abuse controls.
- Run a small pilot before expanding access.

## 26. Open implementation questions

These are implementation choices, not reasons to leave product flows undefined:

1. **Target testnet:** Which network will host test USDT and the settlement contract?
2. **Deposit mechanism:** Is the $10 deposit held in a dedicated contract escrow or another auditable mechanism? It must support reliable refunds.
3. **Multi-participant rewards:** Is the displayed reward per contributor or the total budget shared across winners? The UI and accounting must make this explicit per Stryde.
4. **Private Stryde participation:** Can all organization members participate, or are private Strydes visible to members while participation is separately permissioned?
5. **Verification availability:** Which X/GitHub checks are feasible with available API access and credentials?
6. **Closure and cancellation policy:** What happens to unused Stryde funds after cancellation or expiry? Define before enabling funded Strydes publicly.
7. **Membership management:** What is the MVP mechanism for adding organization members, given that private-Stryde invitation links are out of scope?
8. **Review authority:** Is the owner the only reviewer initially, or can other members be assigned reviewer permissions?

## 27. Product success measures

For the testnet MVP, measure:

- Organization creation completion rate.
- Deposit transaction success/failure rate.
- Percentage of created Strydes that become funded and published.
- Contributor application/claim conversion.
- Time from submission to review decision.
- Reward settlement success rate and time to confirmation.
- Failed or stuck funding, refund, and payout operations.
- Repeat contributor and organization activity.
- Abuse rate for organization creation and faucet claims.

Do not use raw account or organization creation as the sole success measure. The meaningful signal is that organizations publish funded Strydes and contributors complete work successfully.

---

## Final implementation guidance

Build the MVP around **correct state transitions and financial invariants first**, then layer on discovery and polish. Funding, deposit refunds, participant selection, approvals, and payouts must be server-validated and auditable. Frontend state is never proof that a transaction succeeded.

Keep the $10 refundable organization deposit, Stryde reward budget, 5% creator fee, testnet token, and settlement records separate throughout the application. This separation is central to reliability and to supporting additional networks or assets later without redesigning the business rules.
