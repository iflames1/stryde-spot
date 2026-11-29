-- On-chain verification is a capability of the platform, not of one network.
--
-- The provider was named after the chain the product used to be built for. The
-- name outlived the positioning: no condition in the catalog ever offered it, so
-- the rename carries no configured requirement with it. The constraint is
-- replaced rather than edited in place because applied migrations are immutable.

ALTER TABLE stryde_requirements
    DROP CONSTRAINT IF EXISTS stryde_requirements_provider_valid;

UPDATE stryde_requirements
    SET provider = 'chain'
    WHERE provider = 'botchain';

ALTER TABLE stryde_requirements
    ADD CONSTRAINT stryde_requirements_provider_valid CHECK (provider IN (
        'github', 'x', 'chain', 'url', 'api', 'file', 'human', 'ai'
    ));
