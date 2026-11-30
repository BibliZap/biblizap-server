-- Store approximate 2-character country provenance for successful searches
ALTER TABLE bbz_events
    ADD COLUMN IF NOT EXISTS country_code VARCHAR(2)
        CHECK (country_code IS NULL OR country_code ~ '^[A-Z0-9]{2}$');

CREATE INDEX IF NOT EXISTS idx_bbz_events_country_code
    ON bbz_events(country_code)
    WHERE country_code IS NOT NULL;
