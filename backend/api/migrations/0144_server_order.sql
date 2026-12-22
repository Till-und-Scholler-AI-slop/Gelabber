-- GEL-189: the place a member gave the server on their own rail, from 0.
-- NULL until they first order their servers and for every server they join
-- after that: those come last, by when they joined (`servers::order`).
-- Leaving deletes the row and with it the place.
ALTER TABLE server_members ADD COLUMN rail_position INTEGER;
