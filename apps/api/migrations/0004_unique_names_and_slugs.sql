-- ─── Names are unique where people can see them, and slugs address the network ─
--
-- A slug is how a resource is addressed, and two organizations could slugify to
-- values that differ only by a suffix nobody chose. A name is what people
-- actually read and say out loud, so two live resources cannot share one: an
-- organization cannot have two projects called "Wallet", and two organizations
-- cannot both be "Flames".
--
-- Comparison is case-insensitive, because "Flames" and "flames" are the same
-- name to a reader. Archived rows are excluded, so archiving releases the name
-- for reuse rather than holding it forever.
--
-- Each constraint is preceded by a repair. Until now a project slug was unique
-- only within its organization and a name was not unique at all, so a database
-- with history holds rows the new constraints would reject. Creating the index
-- first would fail and the service would not start, which is not an acceptable
-- way to find out. The repairs pick a winner and give the others a distinct
-- value, so this applies to a database in use and not only to an empty one.
--
-- The winner is always the oldest row, because its links are the ones most likely
-- to be in circulation. Renaming is deterministic rather than random, so running
-- this against two copies of the same database produces the same result.

-- ─── Repair: duplicate organization names ─────────────────────────────────────

CREATE TEMPORARY TABLE organization_name_clashes ON COMMIT DROP AS
SELECT id,
       name,
       row_number() OVER (PARTITION BY lower(name) ORDER BY created_at, id) AS position
FROM organizations
WHERE status <> 'archived';

DO $$
DECLARE
    clash RECORD;
    candidate text;
    attempt int;
BEGIN
    FOR clash IN SELECT * FROM organization_name_clashes WHERE position > 1 ORDER BY position LOOP
        attempt := clash.position;
        LOOP
            -- Organizations allow 80 characters, so the suffix fits after a
            -- truncation that leaves room for it.
            candidate := left(clash.name, 74) || ' ' || attempt;
            EXIT WHEN NOT EXISTS (
                SELECT 1 FROM organizations
                WHERE lower(name) = lower(candidate) AND id <> clash.id
            );
            attempt := attempt + 1;
        END LOOP;

        UPDATE organizations SET name = candidate WHERE id = clash.id;
    END LOOP;
END $$;

CREATE UNIQUE INDEX organizations_name_key
    ON organizations (lower(name))
    WHERE status <> 'archived';

-- ─── Repair: duplicate project names within one organization ──────────────────

CREATE TEMPORARY TABLE project_name_clashes ON COMMIT DROP AS
SELECT id,
       name,
       organization_id,
       row_number() OVER (
           PARTITION BY organization_id, lower(name)
           ORDER BY created_at, id
       ) AS position
FROM projects
WHERE status <> 'archived';

DO $$
DECLARE
    clash RECORD;
    candidate text;
    attempt int;
BEGIN
    FOR clash IN SELECT * FROM project_name_clashes WHERE position > 1 ORDER BY position LOOP
        attempt := clash.position;
        LOOP
            -- Projects allow 120 characters.
            candidate := left(clash.name, 114) || ' ' || attempt;
            EXIT WHEN NOT EXISTS (
                SELECT 1 FROM projects
                WHERE organization_id = clash.organization_id
                  AND lower(name) = lower(candidate)
                  AND id <> clash.id
            );
            attempt := attempt + 1;
        END LOOP;

        UPDATE projects SET name = candidate WHERE id = clash.id;
    END LOOP;
END $$;

CREATE UNIQUE INDEX projects_org_name_key
    ON projects (organization_id, lower(name))
    WHERE status <> 'archived';

-- ─── Repair: duplicate project slugs across organizations ─────────────────────
--
-- A slug answers a network-wide question now, so the repair is network-wide too.

CREATE TEMPORARY TABLE project_slug_clashes ON COMMIT DROP AS
SELECT id,
       slug,
       row_number() OVER (PARTITION BY lower(slug) ORDER BY created_at, id) AS position
FROM projects
WHERE status <> 'archived';

DO $$
DECLARE
    clash RECORD;
    candidate text;
    attempt int;
BEGIN
    FOR clash IN SELECT * FROM project_slug_clashes WHERE position > 1 ORDER BY position LOOP
        attempt := clash.position;
        LOOP
            -- A slug allows 40 characters and must match
            -- ^[a-z0-9][a-z0-9-]{2,39}$, so a truncated seed keeps its shape and
            -- the numeric suffix is legal.
            candidate := left(clash.slug, 36) || '-' || attempt;
            EXIT WHEN NOT EXISTS (
                SELECT 1 FROM projects
                WHERE lower(slug) = lower(candidate) AND id <> clash.id
            );
            attempt := attempt + 1;
        END LOOP;

        UPDATE projects SET slug = candidate WHERE id = clash.id;
    END LOOP;
END $$;

-- ─── A project slug is an address, so it spans the whole network ──────────────
--
-- Project slugs were unique within their organization only, which meant a slug
-- on its own did not identify anything. Anything that wanted to point at one
-- project had to be told which organization to look in, and the easy way out of
-- that is to put a UUID in the link. Unique across the network removes the
-- question, and a link can carry the slug alone.

CREATE UNIQUE INDEX projects_slug_key
    ON projects (slug)
    WHERE status <> 'archived';
