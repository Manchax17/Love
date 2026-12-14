CREATE TABLE photos (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    couple_id uuid REFERENCES couples(id),
    object_key text NOT NULL UNIQUE,
    byte_size integer NOT NULL CHECK (byte_size BETWEEN 1 AND 8388608),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX photos_album_idx ON photos (couple_id, created_at DESC, id DESC);
CREATE INDEX photos_owner_idx ON photos (owner_id);
CREATE UNIQUE INDEX photos_one_avatar_idx ON photos (owner_id) WHERE couple_id IS NULL;

CREATE TABLE object_cleanup (
    object_key text PRIMARY KEY,
    eligible_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX object_cleanup_eligible_idx ON object_cleanup (eligible_at);

CREATE FUNCTION queue_photo_cleanup() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        INSERT INTO object_cleanup (object_key) VALUES (OLD.object_key) ON CONFLICT DO NOTHING;
        RETURN OLD;
    END IF;
    IF OLD.object_key <> NEW.object_key THEN
        INSERT INTO object_cleanup (object_key) VALUES (OLD.object_key) ON CONFLICT DO NOTHING;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER queue_photo_cleanup AFTER DELETE OR UPDATE OF object_key ON photos
FOR EACH ROW EXECUTE FUNCTION queue_photo_cleanup();
