CREATE TABLE IF NOT EXISTS measurements
(
    id                     INTEGER PRIMARY KEY AUTOINCREMENT,
    user_key               TEXT    NOT NULL,
    operator               TEXT    NOT NULL,
    city                   TEXT    NOT NULL,
    asn                    TEXT,
    is_mobile              INTEGER NOT NULL DEFAULT 0 CHECK (is_mobile IN (0, 1)),
    download_mbps          REAL    NOT NULL CHECK (download_mbps >= 0),
    upload_mbps            REAL    NOT NULL CHECK (upload_mbps >= 0),
    ping_ms                REAL    NOT NULL CHECK (ping_ms >= 0),
    jitter_ms              REAL    NOT NULL CHECK (jitter_ms >= 0),
    stability_cv           REAL CHECK (
        stability_cv IS NULL
            OR stability_cv >= 0
        ),
    has_radio_log          INTEGER NOT NULL DEFAULT 0 CHECK (has_radio_log IN (0, 1)),
    median_rsrp            REAL,
    median_rsrq            REAL,
    median_sinr            REAL,
    tower_switches_per_min REAL,
    score                  REAL    NOT NULL CHECK (score >= 0),
    max_score              REAL    NOT NULL CHECK (max_score IN (7.0, 10.0)),
    created_at             INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE INDEX IF NOT EXISTS idx_meas_city_time ON measurements (city, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_meas_op_city_time ON measurements (operator, city, created_at DESC);

CREATE TABLE IF NOT EXISTS user_daily_limits
(
    user_key        TEXT    NOT NULL,
    day_utc         INTEGER NOT NULL,
    speedtests_used INTEGER NOT NULL DEFAULT 0 CHECK (speedtests_used >= 0),
    analyses_used   INTEGER NOT NULL DEFAULT 0 CHECK (analyses_used >= 0),
    PRIMARY KEY (user_key, day_utc)
) STRICT,
    WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS best_results
(
    scope              TEXT PRIMARY KEY,
    best_download_mbps REAL    NOT NULL CHECK (best_download_mbps >= 0),
    best_upload_mbps   REAL    NOT NULL CHECK (best_upload_mbps >= 0),
    best_ping_ms       REAL    NOT NULL CHECK (best_ping_ms >= 0),
    best_jitter_ms     REAL    NOT NULL CHECK (best_jitter_ms >= 0),
    updated_at         INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

ALTER TABLE measurements
    ADD COLUMN is_best_download INTEGER NOT NULL DEFAULT 0 CHECK (is_best_download IN (0, 1));
ALTER TABLE measurements
    ADD COLUMN is_best_upload INTEGER NOT NULL DEFAULT 0 CHECK (is_best_upload IN (0, 1));
ALTER TABLE measurements
    ADD COLUMN is_best_ping INTEGER NOT NULL DEFAULT 0 CHECK (is_best_ping IN (0, 1));
ALTER TABLE measurements
    ADD COLUMN is_best_jitter INTEGER NOT NULL DEFAULT 0 CHECK (is_best_jitter IN (0, 1));
ALTER TABLE measurements
    ADD COLUMN is_all_best INTEGER NOT NULL DEFAULT 0 CHECK (is_all_best IN (0, 1));

/*
fsck it just boom fsck good i have my backups but formatting
RustRover now piece of shiiit
*/
