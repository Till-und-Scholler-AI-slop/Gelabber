-- GEL-87: "Über mich" takes up to 300 characters, counted as typed with its
-- formatting characters (`validate::BIO_MAX`).

ALTER TABLE users DROP CONSTRAINT users_bio_length;
ALTER TABLE users
    ADD CONSTRAINT users_bio_length CHECK (char_length(bio) BETWEEN 1 AND 300);
