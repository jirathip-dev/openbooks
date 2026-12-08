CREATE TABLE ledger.period (
    org_id bigint NOT NULL REFERENCES ledger.org (org_id),
    month date NOT NULL CHECK (extract(day FROM month) = 1),
    locked boolean NOT NULL,
    reason text NOT NULL CHECK (reason <> ''),
    reopened integer NOT NULL DEFAULT 0 CHECK (reopened >= 0),
    PRIMARY KEY (org_id, month)
);

CREATE FUNCTION ledger.entry_in_open_month() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM ledger.period WHERE org_id = NEW.org_id
        AND month = date_trunc('month', NEW.entry_date)::date AND locked) THEN
        RAISE EXCEPTION 'month % is locked', to_char(NEW.entry_date, 'YYYY-MM')
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER entry_in_open_month
    BEFORE INSERT ON ledger.entry
    FOR EACH ROW EXECUTE FUNCTION ledger.entry_in_open_month();

INSERT INTO openbooks.schema_version (version) VALUES (14);
