use crate::{Refusal, SaleKind};

/// The signed imbalance of a posting's base-currency legs, or none when there are no legs.
pub fn posting_imbalance(base_amounts: &[i64]) -> Result<Option<i64>, Refusal> {
    if base_amounts.is_empty() {
        return Ok(None);
    }
    let mut sum: i64 = 0;
    for &amount in base_amounts {
        sum = sum.checked_add(amount).ok_or(Refusal::OVERFLOW)?;
    }
    Ok(Some(sum))
}

/// Negates one minor-unit amount for a reversal leg, refusing overflow on `i64::MIN`.
pub fn negate_minor(amount: i64) -> Result<i64, Refusal> {
    amount.checked_neg().ok_or(Refusal::OVERFLOW)
}

/// Negates every minor-unit amount in order, as a reversal entry posts them.
pub fn negate_amounts(amounts: &[i64]) -> Result<Vec<i64>, Refusal> {
    let mut out = Vec::with_capacity(amounts.len());
    for &amount in amounts {
        out.push(negate_minor(amount)?);
    }
    Ok(out)
}

/// The balanced base-currency legs of a year-end closing entry: each result negated, plus the carried sum to retained earnings.
pub fn closing_legs(results: &[i64]) -> Result<Vec<i64>, Refusal> {
    let mut carried: i64 = 0;
    let mut legs = Vec::with_capacity(results.len() + 1);
    for &amount in results {
        carried = carried.checked_add(amount).ok_or(Refusal::OVERFLOW)?;
        negate_minor(carried)?;
        legs.push(negate_minor(amount)?);
    }
    legs.push(carried);
    Ok(legs)
}

/// The signed base-currency legs of a sales document: receivable first, then each income line and tax line.
pub fn sale_posting_legs(kind: SaleKind, line_amounts: &[i64], tax_amounts: &[i64]) -> Result<Vec<i64>, Refusal> {
    let sign = kind.sign();
    let mut total: i64 = 0;
    let mut legs = Vec::with_capacity(1 + line_amounts.len() + tax_amounts.len());
    legs.push(0);
    for &amount in line_amounts {
        total = total.checked_add(amount).ok_or(Refusal::OVERFLOW)?;
        let leg = (-sign).checked_mul(amount).ok_or(Refusal::OVERFLOW)?;
        legs.push(leg);
    }
    for &tax in tax_amounts {
        total = total.checked_add(tax).ok_or(Refusal::OVERFLOW)?;
        let leg = (-sign).checked_mul(tax).ok_or(Refusal::OVERFLOW)?;
        legs.push(leg);
    }
    if let Some(first) = legs.first_mut() {
        *first = sign.checked_mul(total).ok_or(Refusal::OVERFLOW)?;
    }
    Ok(legs)
}

#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::scale::is_rule;

    fn debit_credit_sums(legs: &[i64]) -> (i128, i128) {
        let mut debits: i128 = 0;
        let mut credits: i128 = 0;
        for &amount in legs {
            if amount > 0 {
                debits += i128::from(amount);
            } else if amount < 0 {
                credits += -i128::from(amount);
            }
        }
        (debits, credits)
    }

    fn verify_reversal_and_imbalance(legs: [i64; 3]) {
        let (debits, credits) = debit_credit_sums(&legs);
        match posting_imbalance(&legs) {
            Ok(Some(0)) => {
                assert_eq!(debits, credits);
                if let Ok(rev) = negate_amounts(&legs) {
                    assert!(matches!(posting_imbalance(&rev), Ok(Some(0))));
                    for (orig, flipped) in legs.iter().zip(&rev) {
                        assert_eq!(i128::from(*orig) + i128::from(*flipped), 0);
                    }
                }
            }
            Ok(Some(diff)) => {
                assert_ne!(debits, credits);
                assert_eq!(i128::from(diff), debits - credits);
            }
            Ok(None) => unreachable!(),
            Err(err) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
        }
    }

    fn verify_sale_and_close(kind: SaleKind, l0: i64, l1: i64, t0: i64, r0: i64, r1: i64) {
        if let Ok(legs) = sale_posting_legs(kind, &[l0, l1], &[t0]) {
            assert!(matches!(posting_imbalance(&legs), Ok(Some(0))));
            let (debits, credits) = debit_credit_sums(&legs);
            assert_eq!(debits, credits);
            if let Some(&receivable) = legs.first() {
                assert_eq!(receivable.signum(), kind.sign());
            }
        }
        if let Ok(legs) = closing_legs(&[r0, r1]) {
            assert!(matches!(posting_imbalance(&legs), Ok(Some(0))));
            assert!(negate_amounts(&legs).is_ok());
            if let [c0, c1, _] = legs.as_slice() {
                assert_eq!(i128::from(r0) + i128::from(*c0), 0);
                assert_eq!(i128::from(r1) + i128::from(*c1), 0);
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn posting_and_reversal_laws() {
        assert!(matches!(posting_imbalance(&[]), Ok(None)));
        match negate_minor(i64::MIN) {
            Err(err) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
            Ok(_) => unreachable!(),
        }
        let legs: [i64; 3] = [kani::any(), kani::any(), kani::any()];
        verify_reversal_and_imbalance(legs);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn sale_and_closing_laws() {
        let kind_idx: u8 = kani::any();
        kani::assume(kind_idx < 3);
        let kind = SaleKind::ALL[usize::from(kind_idx)];
        let l0: i64 = kani::any();
        let l1: i64 = kani::any();
        let t0: i64 = kani::any();
        kani::assume(l0 > 0 && l1 > 0 && t0 >= 0);
        let r0: i64 = kani::any();
        let r1: i64 = kani::any();
        verify_sale_and_close(kind, l0, l1, t0, r0, r1);
    }
}
