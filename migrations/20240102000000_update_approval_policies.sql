-- Update approval_policies table to support JSONB configuration
-- This migration updates the schema to support more flexible policy matching

-- Add new columns
ALTER TABLE approval_policies
    ADD COLUMN IF NOT EXISTS match_config JSONB NOT NULL DEFAULT '{}',
    ADD COLUMN IF NOT EXISTS enabled BOOLEAN NOT NULL DEFAULT true,
    ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW();

-- Migrate existing data from match_value to match_config
-- (This handles the case where match_value contains simple string values)
UPDATE approval_policies
SET match_config = CASE
    WHEN match_type = 'cidr' THEN jsonb_build_object('network', match_value)
    WHEN match_type = 'reverse_dns' OR match_type = 'hostname_pattern' THEN jsonb_build_object('pattern', match_value)
    WHEN match_type = 'ip_range' THEN jsonb_build_object('network', match_value)
    WHEN match_type = 'time_window' THEN jsonb_build_object('seconds', CAST(match_value AS INTEGER))
    ELSE '{}'
END
WHERE match_config = '{}';

-- Update match_type values to new naming convention
UPDATE approval_policies
SET match_type = CASE
    WHEN match_type = 'hostname_pattern' THEN 'reverse_dns'
    WHEN match_type = 'ip_range' THEN 'cidr'
    ELSE match_type
END;

-- Drop the old match_value column (keeping for backwards compatibility initially)
-- ALTER TABLE approval_policies DROP COLUMN IF EXISTS match_value;

-- Add index for priority ordering
CREATE INDEX IF NOT EXISTS idx_policies_priority ON approval_policies(priority, created_at);

-- Add index for enabled policies
CREATE INDEX IF NOT EXISTS idx_policies_enabled ON approval_policies(enabled) WHERE enabled = true;

-- Add trigger for updated_at
DROP TRIGGER IF EXISTS update_approval_policies_updated_at ON approval_policies;
CREATE TRIGGER update_approval_policies_updated_at
    BEFORE UPDATE ON approval_policies
    FOR EACH ROW
    EXECUTE FUNCTION update_updated_at_column();

-- Update comments
COMMENT ON COLUMN approval_policies.match_type IS 'Type of match: cidr, reverse_dns, totp, time_window, any';
COMMENT ON COLUMN approval_policies.match_config IS 'JSON configuration for the match type';
COMMENT ON COLUMN approval_policies.action IS 'Action to take: approve, reject, pending';
COMMENT ON COLUMN approval_policies.enabled IS 'Whether this policy is active';
