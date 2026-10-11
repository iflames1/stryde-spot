-- ─── A Stryde is addressed by a short path, and a project lives under its org ──
--
-- Three changes that belong together, because they are one decision about how
-- resources are addressed.
--
-- 1. A Stryde gets an eight-character `path`, so it can be linked as
--    /strydes/{path} rather than /strydes/{uuid}. The uuid stays the primary key
--    and the thing every foreign key points at; only the address changes.
--
-- 2. A project slug is unique within its organization again rather than across
--    the network. Two organizations may both run a project called "Wallet", which
--    means a slug alone no longer identifies one; the organization has to be in
--    the path, which is why the canonical project URL becomes
--    /o/{organization}/{project}.
--
-- 3. Names are bounded at 40 characters. The name and the URL are the same thing,
--    so the name cannot be longer than a slug is allowed to be.

-- ─── 1. Stryde paths ─────────────────────────────────────────────────────────
--
-- The alphabet is Crockford's base32: digits and lowercase letters without `i`,
-- `l`, `o` or `u`. That leaves 32 symbols, so a path is 32^8 ≈ 1.1×10^12 and the
-- four characters people confuse when reading a value aloud or retyping it from a
-- screenshot are not in it.

ALTER TABLE strydes ADD COLUMN path text;

DO $$
DECLARE
    alphabet text := '0123456789abcdefghjkmnpqrstvwxyz';
    target record;
    candidate text;
    attempt int;
BEGIN
    FOR target IN SELECT id FROM strydes WHERE path IS NULL LOOP
        attempt := 0;
        LOOP
            candidate := '';
            FOR position IN 1..8 LOOP
                candidate := candidate
                    || substr(alphabet, 1 + floor(random() * 32)::int, 1);
            END LOOP;

            -- The unique index is what ultimately guarantees this, but checking
            -- here means the index is never violated during the backfill, so a
            -- collision is retried rather than aborting the migration.
            EXIT WHEN NOT EXISTS (SELECT 1 FROM strydes WHERE path = candidate);

            attempt := attempt + 1;
            IF attempt > 20 THEN
                RAISE EXCEPTION 'could not allocate a path for stryde %', target.id;
            END IF;
        END LOOP;

        UPDATE strydes SET path = candidate WHERE id = target.id;
    END LOOP;
END $$;

ALTER TABLE strydes ALTER COLUMN path SET NOT NULL;

ALTER TABLE strydes ADD CONSTRAINT strydes_path_format
    CHECK (path ~ '^[0-9a-z]{8}$');

-- Not partial on status: a draft holds its path from the moment it is created, so
-- nobody else can take the address a draft will eventually be published at.
CREATE UNIQUE INDEX strydes_path_key ON strydes (path);

-- ─── 2. Projects are addressed within their organization ─────────────────────
--
-- The network-wide index is dropped rather than kept alongside the per-organization
-- one. Keeping both would mean the tightest constraint silently won, so a second
-- organization could not reuse a project name even though the product says it may.
--
-- No repair is needed before dropping an index: removing a constraint cannot be
-- violated by existing rows.

DROP INDEX projects_slug_key;

-- ─── 3. Names fit in a path, and short names are allowed ─────────────────────
--
-- A slug is capped at 40 characters and is derived from the name, so a name
-- longer than 40 could not produce one. Capping the name is how "the name is the
-- URL" stays true rather than approximately true.
--
-- The longest live name is 21 characters, so nothing existing is affected.

ALTER TABLE organizations DROP CONSTRAINT organizations_name_length;
ALTER TABLE organizations ADD CONSTRAINT organizations_name_length
    CHECK (char_length(name) BETWEEN 2 AND 40);

ALTER TABLE projects DROP CONSTRAINT projects_name_length;
ALTER TABLE projects ADD CONSTRAINT projects_name_length
    CHECK (char_length(name) BETWEEN 2 AND 40);

-- The minimum slug length drops from three to one. It was arbitrary, and with a
-- derived slug it becomes a rule about names: "UI" or "X" are reasonable project
-- names, and a three-character floor would refuse them for no reason a person
-- could see.

ALTER TABLE organizations DROP CONSTRAINT organizations_slug_format;
ALTER TABLE organizations ADD CONSTRAINT organizations_slug_format
    CHECK (slug ~ '^[a-z0-9]([a-z0-9-]{0,38}[a-z0-9])?$');

ALTER TABLE projects DROP CONSTRAINT projects_slug_format;
ALTER TABLE projects ADD CONSTRAINT projects_slug_format
    CHECK (slug ~ '^[a-z0-9]([a-z0-9-]{0,38}[a-z0-9])?$');
