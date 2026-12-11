use crate::{Currency, Date, Money, Rate, Refusal};

impl Refusal {
    pub const UNKNOWN_TAX_CODE: Self = Self::Rule("the company's pack has no such tax code here");
}

/// When a tax falls due: when the document is issued, or when it is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Due {
    Document,
    Settlement,
}

/// A tax a pack knows, by its code, and when it falls due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaxCode {
    pub code: &'static str,
    pub due: Due,
}

/// A party to a document as the pack sees it: its name and its tax id, if it has one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Party {
    pub name: String,
    pub tax_id: Option<String>,
}

/// A document line: its amount before tax and the tax codes it carries.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Line {
    pub amount: Money,
    pub codes: Vec<String>,
}

/// What a pack reckons tax on: a document's lines, or the part of them a settlement pays, with its party, date and rate.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Document {
    pub lines: Vec<Line>,
    pub party: Party,
    pub date: Date,
    pub currency: Currency,
    pub rate: Rate,
}

impl Document {
    /// The sum of the lines that carry `code`, or of every line with no code given.
    pub fn taxable(&self, code: Option<&str>) -> Result<Money, Refusal> {
        let carries = |line: &&Line| code.is_none_or(|c| line.codes.iter().any(|l| l == c));
        self.lines
            .iter()
            .filter(carries)
            .try_fold(Money::new(0, self.currency), |sum, line| sum.checked_add(line.amount))
    }

    /// Refuses a line code that is not one of `known`.
    pub fn only(&self, known: &[TaxCode]) -> Result<(), Refusal> {
        let mut codes = self.lines.iter().flat_map(|line| &line.codes);
        if codes.all(|c| known.iter().any(|k| k.code == c)) {
            Ok(())
        } else {
            Err(Refusal::UNKNOWN_TAX_CODE)
        }
    }
}

/// One tax a document or settlement carries: its code, what it was reckoned on and the tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaxLine {
    pub code: &'static str,
    pub taxable: Money,
    pub tax: Money,
}

/// A reason a pack offers for a credit or debit note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoteReason {
    pub code: &'static str,
    pub label: &'static str,
}

/// A country's tax rules over plain values: its codes, the tax lines they make, its party check and note reasons.
pub trait TaxPack: Send + Sync {
    fn added(&self) -> &[TaxCode];

    fn withheld(&self) -> &[TaxCode];

    fn document_tax(&self, document: &Document) -> Result<Vec<TaxLine>, Refusal>;

    fn settlement_tax(&self, settled: &Document, withheld: &[&str]) -> Result<Vec<TaxLine>, Refusal>;

    fn check_party(&self, party: &Party) -> Result<(), Refusal>;

    fn note_reasons(&self) -> &[NoteReason];
}

/// The rules of a company that charges and withholds no tax.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTax;

impl TaxPack for NoTax {
    fn added(&self) -> &[TaxCode] {
        &[]
    }

    fn withheld(&self) -> &[TaxCode] {
        &[]
    }

    fn document_tax(&self, document: &Document) -> Result<Vec<TaxLine>, Refusal> {
        document.only(&[]).map(|()| Vec::new())
    }

    fn settlement_tax(&self, settled: &Document, withheld: &[&str]) -> Result<Vec<TaxLine>, Refusal> {
        if withheld.is_empty() {
            self.document_tax(settled)
        } else {
            Err(Refusal::UNKNOWN_TAX_CODE)
        }
    }

    fn check_party(&self, _party: &Party) -> Result<(), Refusal> {
        Ok(())
    }

    fn note_reasons(&self) -> &[NoteReason] {
        &[]
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::scale::is_rule;

    fn mk_doc(currency: Currency, lines: Vec<Line>) -> Document {
        let Ok(date) = Date::new(2026, 1, 1) else {
            unreachable!();
        };
        Document {
            lines,
            party: Party {
                name: String::new(),
                tax_id: None,
            },
            date,
            currency,
            rate: Rate::ONE,
        }
    }

    fn build_doc(xts: Currency, a: i64, b: i64, a_t1: bool, b_t1: bool, b_t2: bool) -> Document {
        let codes0 = if a_t1 { vec![String::from("T1")] } else { Vec::new() };
        let codes1 = match (b_t1, b_t2) {
            (true, true) => vec![String::from("T1"), String::from("T2")],
            (true, false) => vec![String::from("T1")],
            (false, true) => vec![String::from("T2")],
            (false, false) => Vec::new(),
        };
        mk_doc(
            xts,
            vec![
                Line {
                    amount: Money::new(a, xts),
                    codes: codes0,
                },
                Line {
                    amount: Money::new(b, xts),
                    codes: codes1,
                },
            ],
        )
    }

    fn verify_taxable(doc: &Document, xts: Currency, a: i64, b: i64, a_t1: bool, b_t1: bool, b_t2: bool) {
        match (doc.taxable(None), a.checked_add(b)) {
            (Ok(got), Some(sum)) => assert_eq!(got, Money::new(sum, xts)),
            (Err(err), None) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
            _ => unreachable!(),
        }
        let want_t1 = match (a_t1, b_t1) {
            (true, true) => a.checked_add(b),
            (true, false) => Some(a),
            (false, true) => Some(b),
            (false, false) => Some(0),
        };
        match (doc.taxable(Some("T1")), want_t1) {
            (Ok(got), Some(sum)) => assert_eq!(got, Money::new(sum, xts)),
            (Err(err), None) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
            _ => unreachable!(),
        }
        if a_t1
            && !b_t1
            && b_t2
            && let (Ok(tot), Ok(p1), Ok(p2)) = (doc.taxable(None), doc.taxable(Some("T1")), doc.taxable(Some("T2")))
        {
            assert_eq!(p1.checked_add(p2), Ok(tot));
        }
    }

    fn verify_codes(doc: &Document, a_t1: bool, b_t1: bool, b_t2: bool) {
        let known = [TaxCode {
            code: "T1",
            due: Due::Document,
        }];
        match (doc.only(&known), b_t2) {
            (Ok(()), false) => {}
            (Err(err), true) => {
                assert!(is_rule(err, Refusal::UNKNOWN_TAX_CODE));
            }
            _ => unreachable!(),
        }
        let any_code = a_t1 || b_t1 || b_t2;
        match (NoTax.document_tax(doc), any_code) {
            (Ok(lines), false) => {
                assert!(lines.is_empty());
            }
            (Err(err), true) => {
                assert!(is_rule(err, Refusal::UNKNOWN_TAX_CODE));
            }
            _ => unreachable!(),
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn document_taxable_and_code_laws() {
        let Ok(xts) = Currency::new("XTS", 2) else {
            unreachable!();
        };
        let Ok(xaa) = Currency::new("XAA", 2) else {
            unreachable!();
        };
        let a: i64 = kani::any();
        let b: i64 = kani::any();
        let a_t1: bool = kani::any();
        let b_t1: bool = kani::any();
        let b_t2: bool = kani::any();
        let doc = build_doc(xts, a, b, a_t1, b_t1, b_t2);
        verify_taxable(&doc, xts, a, b, a_t1, b_t1, b_t2);
        verify_codes(&doc, a_t1, b_t1, b_t2);

        let mixed = mk_doc(
            xts,
            vec![Line {
                amount: Money::new(a, xaa),
                codes: Vec::new(),
            }],
        );
        assert!(matches!(
            mixed.taxable(None),
            Err(Refusal::CurrencyMismatch { left, right }) if left == xts && right == xaa
        ));
        assert!(matches!(
            NoTax.settlement_tax(&mixed, &["W1"]),
            Err(err) if is_rule(err, Refusal::UNKNOWN_TAX_CODE)
        ));
    }
}
