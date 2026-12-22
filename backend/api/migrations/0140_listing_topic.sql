-- GEL-168: what a listed server is about, one key of a fixed list
-- (`directory::topics`), which each client names in its language. NULL until
-- the owner picked one.
ALTER TABLE server_listings
    ADD COLUMN topic TEXT
        CHECK (topic IN ('gaming', 'music', 'art', 'tech', 'study', 'community', 'other'));

-- Servers already in the directory stay in it, without asking their owners.
UPDATE server_listings SET topic = 'other' WHERE listed;

ALTER TABLE server_listings
    ADD CONSTRAINT server_listings_listed_has_topic CHECK (NOT listed OR topic IS NOT NULL);
