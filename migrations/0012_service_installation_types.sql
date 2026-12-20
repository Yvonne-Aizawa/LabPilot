CREATE TABLE services_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    installation_type TEXT NOT NULL CHECK (installation_type IN ('systemd', 'docker_compose', 'lxc', 'vm', 'docker_container', 'other')),
    description TEXT CHECK (length(description) <= 2000),
    revision INTEGER NOT NULL DEFAULT 1
);

INSERT INTO services_new (id, device_id, name, installation_type, description, revision)
SELECT id, device_id, name, installation_type, description, revision FROM services;

-- Keep previously issued IDs reserved, including those of deleted services.
UPDATE sqlite_sequence SET seq = (SELECT seq FROM sqlite_sequence WHERE name = 'services')
WHERE name = 'services_new' AND EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = 'services');

DROP TABLE services;
ALTER TABLE services_new RENAME TO services;
CREATE INDEX services_device_name ON services(device_id, name COLLATE NOCASE);
