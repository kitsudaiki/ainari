-- kind of the root-disk of a virtual_machine, which is given by hanami at the reservation. A
-- volume doesn't use local disk-space, so its disk_size is 0. All existing virtual_machines have a
-- local root-disk.
ALTER TABLE virtual_machines ADD COLUMN disk_type VARCHAR(16) NOT NULL DEFAULT 'LOCAL';
