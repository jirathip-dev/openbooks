CREATE TABLE ledger.year (
    org_id bigint NOT NULL REFERENCES ledger.org (org_id),
    year smallint NOT NULL CHECK (year BETWEEN 1 AND 9999),
    closed boolean NOT NULL,
    reason text CHECK (reason <> ''),
    reopened integer NOT NULL DEFAULT 0 CHECK (reopened >= 0),
    PRIMARY KEY (org_id, year)
);

ALTER TABLE ledger.entry
    ADD COLUMN closes smallint,
    ADD CONSTRAINT entry_closes_check
        CHECK (closes IS NULL OR (book = 'general' AND entry_date = make_date(closes, 12, 31)));

CREATE OR REPLACE FUNCTION ledger.entry_in_open_month() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.closes IS NOT NULL THEN
        IF NOT EXISTS (SELECT 1 FROM ledger.year WHERE org_id = NEW.org_id AND year = NEW.closes AND closed) THEN
            RAISE EXCEPTION 'year % is not closed', NEW.closes
                USING ERRCODE = 'check_violation';
        END IF;
        RETURN NEW;
    END IF;
    IF EXISTS (SELECT 1 FROM ledger.year WHERE org_id = NEW.org_id
        AND year = extract(year FROM NEW.entry_date) AND closed) THEN
        RAISE EXCEPTION 'year % is closed', extract(year FROM NEW.entry_date)
            USING ERRCODE = 'check_violation';
    END IF;
    IF EXISTS (SELECT 1 FROM ledger.period WHERE org_id = NEW.org_id
        AND month = date_trunc('month', NEW.entry_date)::date AND locked) THEN
        RAISE EXCEPTION 'month % is locked', to_char(NEW.entry_date, 'YYYY-MM')
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

INSERT INTO openbooks.schema_version (version) VALUES (15);
