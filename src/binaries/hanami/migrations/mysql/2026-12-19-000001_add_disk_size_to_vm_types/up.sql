-- size of the local root-disk of the virtual_machines of a vm-type in GiB, which was given with
-- every reservation before. Existing vm-types get the former default of sakura.
ALTER TABLE vm_types ADD COLUMN disk_size BIGINT NOT NULL DEFAULT 5 CHECK (disk_size > 0)
    AFTER amount_of_memory;
