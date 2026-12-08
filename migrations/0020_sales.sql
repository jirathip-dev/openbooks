ALTER TABLE ledger.document
    DROP CONSTRAINT document_kind_check,
    ADD CONSTRAINT document_kind_check CHECK (kind IN ('journal', 'invoice', 'credit_note', 'debit_note')),
    ADD CONSTRAINT document_sale_in_sales CHECK (kind = 'journal' OR book = 'sales'),
    ADD COLUMN reference_id bigint,
    ADD FOREIGN KEY (org_id, reference_id) REFERENCES ledger.document (org_id, document_id),
    ADD CONSTRAINT document_reference_on_notes CHECK (reference_id IS NULL OR kind IN ('credit_note', 'debit_note'));

ALTER TABLE ledger.document_line
    ADD COLUMN tax_codes text[] NOT NULL DEFAULT '{}';

INSERT INTO openbooks.schema_version (version) VALUES (20);
