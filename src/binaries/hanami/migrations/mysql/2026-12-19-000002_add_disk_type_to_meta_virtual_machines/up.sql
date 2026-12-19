-- kind of the root-disk of a virtual_machine. A volume doesn't use local disk-space of the host,
-- so its disk_size is 0. All existing virtual_machines have a local root-disk.
ALTER TABLE meta_virtual_machines ADD COLUMN disk_type VARCHAR(16) NOT NULL DEFAULT 'LOCAL'
    AFTER disk_size;
