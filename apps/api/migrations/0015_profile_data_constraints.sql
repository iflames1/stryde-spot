ALTER TABLE users
    ADD CONSTRAINT users_other_links_array
        CHECK (jsonb_typeof(other_links) = 'array'),
    ADD CONSTRAINT users_profile_url_length
        CHECK (
            (website_url IS NULL OR char_length(website_url) <= 2048)
            AND (github_url IS NULL OR char_length(github_url) <= 2048)
            AND (x_url IS NULL OR char_length(x_url) <= 2048)
        );
