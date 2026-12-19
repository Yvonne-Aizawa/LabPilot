ALTER TABLE locations ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;
ALTER TABLE devices ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;

CREATE TABLE inventory_create_receipts (
    collection TEXT NOT NULL,
    request_id TEXT NOT NULL,
    record_id INTEGER NOT NULL,
    fingerprint BLOB NOT NULL,
    expires_at INTEGER NOT NULL DEFAULT (unixepoch() + 86400),
    PRIMARY KEY (collection, request_id)
);
CREATE INDEX inventory_receipt_expiry ON inventory_create_receipts(expires_at);
