-- PARITY-003: a strategy can be taken out of the library list. It is hidden,
-- not deleted: results, discovery runs and the research history refer to it.
ALTER TABLE strategy_def ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1));

-- DB-CANDLE-INDEX-001: UNIQUE(dataset_id, timestamp) already is this index.
DROP INDEX idx_candles_dataset_ts;
