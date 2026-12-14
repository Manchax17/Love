CREATE TABLE auth_limits (
    key bytea PRIMARY KEY CHECK (octet_length(key) = 32),
    attempts integer NOT NULL CHECK (attempts > 0),
    window_expires_at timestamptz NOT NULL
);

CREATE INDEX auth_limits_expiry_idx ON auth_limits (window_expires_at);
