CREATE TABLE credential_key (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    fingerprint BLOB NOT NULL CHECK (length(fingerprint) = 32)
);

CREATE TABLE provider_credentials (
    id INTEGER PRIMARY KEY,
    nonce BLOB NOT NULL CHECK (length(nonce) = 24),
    ciphertext BLOB NOT NULL CHECK (length(ciphertext) >= 16)
);
