-- volume, which is the root-disk of a virtual_machine with the disk_type VOLUME. It is set by the
-- create-call and NULL for a local root-disk.
ALTER TABLE virtual_machines ADD COLUMN volume_uuid VARCHAR(40);
