ALTER TABLE locations ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;
ALTER TABLE devices ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;

-- Keep the creation receipt even if the inventory record is edited or deleted.
CREATE TABLE inventory_create_receipts (
    collection TEXT NOT NULL,
    request_id TEXT NOT NULL,
    response TEXT NOT NULL,
    PRIMARY KEY (collection, request_id)
);
