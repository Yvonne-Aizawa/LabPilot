CREATE TABLE services (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    installation_type TEXT NOT NULL CHECK (installation_type IN ('systemd', 'docker_compose', 'other')),
    description TEXT CHECK (length(description) <= 2000)
);
CREATE INDEX services_device_name ON services(device_id, name COLLATE NOCASE);
