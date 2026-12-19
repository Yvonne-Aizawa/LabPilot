ALTER TABLE devices ADD COLUMN device_type TEXT NOT NULL DEFAULT 'other'
    CHECK (device_type IN ('physical_server', 'vm', 'lxc', 'docker_container', 'network_device', 'other'));
