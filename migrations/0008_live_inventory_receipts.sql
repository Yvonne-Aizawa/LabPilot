CREATE INDEX inventory_receipt_record
    ON inventory_create_receipts(collection, json_extract(response, '$.id'));

DELETE FROM inventory_create_receipts
WHERE collection = 'locations' AND json_extract(response, '$.id') NOT IN (SELECT id FROM locations);

CREATE TRIGGER delete_locations_receipt AFTER DELETE ON locations BEGIN
    DELETE FROM inventory_create_receipts
    WHERE collection = 'locations' AND json_extract(response, '$.id') = OLD.id;
END;

DELETE FROM inventory_create_receipts
WHERE collection = 'devices' AND json_extract(response, '$.id') NOT IN (SELECT id FROM devices);

CREATE TRIGGER delete_devices_receipt AFTER DELETE ON devices BEGIN
    DELETE FROM inventory_create_receipts
    WHERE collection = 'devices' AND json_extract(response, '$.id') = OLD.id;
END;
