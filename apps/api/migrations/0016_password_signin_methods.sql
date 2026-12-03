-- A verified account email may back both Google and password sign-in on the
-- same account. The unique users.primary_email index still owns the address.
DROP INDEX auth_identities_email_key;

CREATE UNIQUE INDEX auth_identities_email_provider_key
    ON auth_identities (email, provider)
    WHERE provider IN ('password', 'google') AND email IS NOT NULL;
