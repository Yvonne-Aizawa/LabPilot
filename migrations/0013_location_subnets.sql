CREATE TABLE subnets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    location_id INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    cidr TEXT NOT NULL,
    vlan_id INTEGER CHECK (vlan_id BETWEEN 1 AND 4094),
    gateway TEXT,
    revision INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX subnets_location_name ON subnets(location_id, name COLLATE NOCASE, id);
