-- GEL-112: a file its author marked as a spoiler. Clients cover it until the
-- reader reveals it; whoever may read the message may load it as before.
ALTER TABLE attachments ADD COLUMN spoiler BOOLEAN NOT NULL DEFAULT false;
