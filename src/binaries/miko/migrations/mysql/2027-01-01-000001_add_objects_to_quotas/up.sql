-- maximum number of objects (files and directories) and maximum size of all files together in GiB
-- of the object store of a project
ALTER TABLE quotas ADD COLUMN max_object INT NOT NULL DEFAULT 10000 AFTER max_volume_size;
ALTER TABLE quotas ADD COLUMN max_object_size INT NOT NULL DEFAULT 10 AFTER max_object;
