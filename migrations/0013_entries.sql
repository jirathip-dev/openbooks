ALTER TABLE ledger.entry DROP CONSTRAINT entry_book_check;

ALTER TABLE ledger.entry
    ADD CONSTRAINT entry_book_check CHECK (book IN ('general', 'receipts', 'payments', 'purchases', 'sales')),
    ADD COLUMN number text,
    ADD COLUMN origin text CHECK (origin <> ''),
    ADD COLUMN hash text,
    ADD COLUMN reverses bigint,
    ADD UNIQUE (org_id, number),
    ADD UNIQUE (org_id, origin),
    ADD UNIQUE (org_id, reverses),
    ADD FOREIGN KEY (org_id, number) REFERENCES ledger.number (org_id, number),
    ADD FOREIGN KEY (org_id, reverses) REFERENCES ledger.entry (org_id, entry_id);

ALTER TABLE ledger.series
    ADD COLUMN imported boolean NOT NULL DEFAULT false,
    DROP CONSTRAINT series_check,
    ADD CONSTRAINT series_check CHECK (book IS NOT NULL OR document IS NOT NULL OR imported),
    ADD CONSTRAINT series_imported_check CHECK (NOT imported OR (book IS NULL AND document IS NULL));

INSERT INTO openbooks.schema_version (version) VALUES (13);
