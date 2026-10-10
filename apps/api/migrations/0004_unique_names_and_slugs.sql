-- ─── Names are unique where people can see them, and slugs address the network ─
--
-- A slug is how a resource is addressed, and two organizations can slugify to
-- values that differ only by a suffix nobody chose. A name is what people
-- actually read and say out loud, so two live resources cannot share one: an
-- organization cannot have two projects called "Wallet", and two organizations
-- cannot both be "Flames".
--
-- Comparison is case-insensitive, because "Flames" and "flames" are the same
-- name to a reader. Archived rows are excluded, so archiving releases the name
-- for reuse rather than holding it forever.

CREATE UNIQUE INDEX organizations_name_key
    ON organizations (lower(name))
    WHERE status <> 'archived';

CREATE UNIQUE INDEX projects_org_name_key
    ON projects (organization_id, lower(name))
    WHERE status <> 'archived';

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
