-- maximum number of volumes and maximum size of all volumes together in GiB of a project
ALTER TABLE quotas ADD COLUMN max_volume INTEGER NOT NULL DEFAULT 10;
ALTER TABLE quotas ADD COLUMN max_volume_size INTEGER NOT NULL DEFAULT 100;
