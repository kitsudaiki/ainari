-- maximum number of volumes and maximum size of all volumes together in GiB of a project
ALTER TABLE quotas ADD COLUMN max_volume INT NOT NULL DEFAULT 10 AFTER max_floating_ip;
ALTER TABLE quotas ADD COLUMN max_volume_size INT NOT NULL DEFAULT 100 AFTER max_volume;
