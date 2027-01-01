-- maximum number of objects (files and directories) and maximum size of all files together in GiB
-- of the object store of a project
ALTER TABLE quotas ADD COLUMN max_object INTEGER NOT NULL DEFAULT 10000;
ALTER TABLE quotas ADD COLUMN max_object_size INTEGER NOT NULL DEFAULT 10;
