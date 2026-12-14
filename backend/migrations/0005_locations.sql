CREATE TABLE location_preferences (
    user_id uuid PRIMARY KEY REFERENCES couple_members(user_id) ON DELETE CASCADE,
    enabled boolean NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE locations (
    user_id uuid PRIMARY KEY REFERENCES location_preferences(user_id) ON DELETE CASCADE,
    latitude double precision NOT NULL CHECK (latitude BETWEEN -90 AND 90),
    longitude double precision NOT NULL CHECK (longitude BETWEEN -180 AND 180),
    updated_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (expires_at > updated_at)
);

CREATE INDEX locations_expiry_idx ON locations (expires_at);
