CREATE TABLE couples (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    started_on date,
    ended_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE couple_members (
    user_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    couple_id uuid NOT NULL REFERENCES couples(id) ON DELETE CASCADE,
    slot smallint NOT NULL CHECK (slot IN (1, 2)),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (couple_id, slot)
);

CREATE TABLE couple_invitations (
    issuer_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    code_hash bytea NOT NULL UNIQUE CHECK (octet_length(code_hash) = 32),
    expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX couple_invitations_expiry_idx ON couple_invitations (expires_at);
