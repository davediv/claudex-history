-- How many sessions each store held when it was last listed, for the
-- "stores found" report the first run and settings show (US-01).
ALTER TABLE stores ADD COLUMN session_count INTEGER NOT NULL DEFAULT 0;
