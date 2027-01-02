-- key_type names the kind of the public-key (SSH or WIREGUARD); existing public-keys are all
-- ssh-keys
ALTER TABLE public_keys
    ADD COLUMN key_type VARCHAR(16) NOT NULL DEFAULT 'SSH';
