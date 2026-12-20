-- Existing devices.ip values remain available without implying subnet membership.
CREATE UNIQUE INDEX devices_id_location ON devices(id, location_id);
CREATE UNIQUE INDEX subnets_id_location ON subnets(id, location_id);

CREATE TABLE device_addresses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id INTEGER NOT NULL,
    location_id INTEGER NOT NULL,
    subnet_id INTEGER NOT NULL,
    interface TEXT NOT NULL CHECK (length(trim(interface)) BETWEEN 1 AND 120),
    address TEXT NOT NULL,
    UNIQUE (subnet_id, address),
    FOREIGN KEY (device_id, location_id) REFERENCES devices(id, location_id) ON DELETE CASCADE,
    FOREIGN KEY (subnet_id, location_id) REFERENCES subnets(id, location_id)
);
CREATE INDEX device_addresses_device ON device_addresses(device_id, interface);
