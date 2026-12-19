-- Retain consumed keys after deletion, but discard the deleted inventory data.
CREATE INDEX inventory_receipt_record
    ON inventory_create_receipts(collection, json_extract(response, '$.id'));

UPDATE inventory_create_receipts SET response = 'null'
WHERE collection = 'locations' AND json_extract(response, '$.id') NOT IN (SELECT id FROM locations);

CREATE TRIGGER delete_locations_receipt AFTER DELETE ON locations BEGIN
    UPDATE inventory_create_receipts SET response = 'null'
    WHERE collection = 'locations' AND json_extract(response, '$.id') = OLD.id;
END;

UPDATE inventory_create_receipts SET response = 'null'
WHERE collection = 'devices' AND json_extract(response, '$.id') NOT IN (SELECT id FROM devices);

CREATE TRIGGER delete_devices_receipt AFTER DELETE ON devices BEGIN
    UPDATE inventory_create_receipts SET response = 'null'
    WHERE collection = 'devices' AND json_extract(response, '$.id') = OLD.id;
END;
