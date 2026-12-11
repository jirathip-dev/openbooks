use std::cmp::Reverse;
use std::fmt;

use crate::scale::div_round;
use crate::{BasisPoints, Quantity, Rate, Refusal};

impl Refusal {
    pub const BAD_CURRENCY: Self = Self::Rule("a currency is three capital letters with at most four minor places");
    pub const OVERFLOW: Self = Self::Rule("the amount is too large");
    pub const NO_WEIGHTS: Self = Self::Rule("an allocation needs at least one line with a weight");
}

/// A currency by its three-letter code and the number of its minor places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Currency {
    code: [u8; 3],
    places: u8,
}

impl Currency {
    pub fn new(code: &str, places: u8) -> Result<Self, Refusal> {
        let code: [u8; 3] = code.as_bytes().try_into().map_err(|_| Refusal::BAD_CURRENCY)?;
        if code.iter().all(u8::is_ascii_uppercase) && places <= 4 {
            Ok(Self { code, places })
        } else {
            Err(Refusal::BAD_CURRENCY)
        }
    }

    pub fn code(&self) -> &str {
        std::str::from_utf8(&self.code).unwrap_or_default()
    }

    pub fn places(self) -> u8 {
        self.places
    }

    fn minor_per_major(self) -> i128 {
        10_i128.pow(u32::from(self.places))
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// An amount in whole minor units of one currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    minor: i64,
    currency: Currency,
}

impl Money {
    pub fn new(minor: i64, currency: Currency) -> Self {
        Self { minor, currency }
    }

    pub fn minor(self) -> i64 {
        self.minor
    }

    pub fn currency(self) -> Currency {
        self.currency
    }

    pub fn checked_add(self, other: Self) -> Result<Self, Refusal> {
        let minor = self
            .same(other)?
            .minor
            .checked_add(other.minor)
            .ok_or(Refusal::OVERFLOW)?;
        Ok(Self { minor, ..self })
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, Refusal> {
        let minor = self
            .same(other)?
            .minor
            .checked_sub(other.minor)
            .ok_or(Refusal::OVERFLOW)?;
        Ok(Self { minor, ..self })
    }

    pub fn checked_neg(self) -> Result<Self, Refusal> {
        let minor = self.minor.checked_neg().ok_or(Refusal::OVERFLOW)?;
        Ok(Self { minor, ..self })
    }

    /// This amount times a share in basis points, rounded half away from zero.
    pub fn share(self, share: BasisPoints) -> Result<Self, Refusal> {
        self.scaled(i128::from(share.0), i128::from(BasisPoints::WHOLE))
    }

    /// This amount as a unit price times a quantity, rounded half away from zero.
    pub fn times(self, quantity: Quantity) -> Result<Self, Refusal> {
        self.scaled(i128::from(quantity.0), i128::from(Quantity::SCALE))
    }

    /// This amount in another currency at a rate, rounded half away from zero.
    pub fn convert(self, rate: Rate, to: Currency) -> Result<Self, Refusal> {
        let numerator = i128::from(self.minor)
            .checked_mul(i128::from(rate.e8()))
            .and_then(|n| n.checked_mul(to.minor_per_major()))
            .ok_or(Refusal::OVERFLOW)?;
        let denominator = i128::from(Rate::SCALE) * self.currency.minor_per_major();
        Ok(Self {
            minor: div_round(numerator, denominator)?,
            currency: to,
        })
    }

    /// This amount split across lines by weight, the parts summing to it to the last minor unit.
    pub fn allocate(self, weights: &[u64]) -> Result<Vec<Self>, Refusal> {
        let total: u128 = weights.iter().map(|w| u128::from(*w)).sum();
        let total = i128::try_from(total).map_err(|_| Refusal::OVERFLOW)?;
        if total == 0 {
            return Err(Refusal::NO_WEIGHTS);
        }
        let amount = i128::from(self.minor);
        let mut parts = Vec::with_capacity(weights.len());
        let mut remainders = Vec::with_capacity(weights.len());
        for (line, weight) in weights.iter().enumerate() {
            let exact = amount.checked_mul(i128::from(*weight)).ok_or(Refusal::OVERFLOW)?;
            parts.push(exact / total);
            remainders.push((Reverse((exact % total).unsigned_abs()), line));
        }
        let left_over = amount - parts.iter().sum::<i128>();
        remainders.sort_unstable();
        for (_, line) in remainders
            .iter()
            .take(usize::try_from(left_over.unsigned_abs()).unwrap_or(usize::MAX))
        {
            if let Some(part) = parts.get_mut(*line) {
                *part += left_over.signum();
            }
        }
        let mut out = Vec::with_capacity(parts.len());
        for minor in parts {
            out.push(Self {
                minor: i64::try_from(minor).map_err(|_| Refusal::OVERFLOW)?,
                ..self
            });
        }
        Ok(out)
    }

    fn scaled(self, by: i128, scale: i128) -> Result<Self, Refusal> {
        Ok(Self {
            minor: div_round(i128::from(self.minor) * by, scale)?,
            ..self
        })
    }

    fn same(self, other: Self) -> Result<Self, Refusal> {
        if self.currency == other.currency {
            Ok(self)
        } else {
            Err(Refusal::CurrencyMismatch {
                left: self.currency,
                right: other.currency,
            })
        }
    }
}

/// An amount in its own currency with its value in the base currency of the books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Valued {
    amount: Money,
    base: Money,
}

impl Valued {
    pub fn at(amount: Money, rate: Rate, base: Currency) -> Result<Self, Refusal> {
        if amount.currency == base && rate != Rate::ONE {
            return Err(Refusal::BAD_RATE);
        }
        Ok(Self {
            amount,
            base: amount.convert(rate, base)?,
        })
    }

    pub fn amount(self) -> Money {
        self.amount
    }

    pub fn base(self) -> Money {
        self.base
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::scale::is_rule;

    fn verify_arithmetic_and_isolation(c1: Currency, c2: Currency) {
        let a: i64 = kani::any();
        let b: i64 = kani::any();
        let m1 = Money::new(a, c1);
        let m2 = Money::new(b, c2);
        assert!(matches!(
            m1.checked_add(m2),
            Err(Refusal::CurrencyMismatch { left, right }) if left == c1 && right == c2
        ));
        assert!(matches!(
            m1.checked_sub(m2),
            Err(Refusal::CurrencyMismatch { left, right }) if left == c1 && right == c2
        ));

        let same_b = Money::new(b, c1);
        match (m1.checked_add(same_b), a.checked_add(b)) {
            (Ok(added), Some(sum)) => {
                assert_eq!(added, Money::new(sum, c1));
                assert!(matches!(added.checked_sub(same_b), Ok(back) if back == m1));
            }
            (Err(err), None) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
            _ => unreachable!(),
        }
        match (m1.checked_neg(), a.checked_neg()) {
            (Ok(neg), Some(want)) => {
                assert_eq!(neg, Money::new(want, c1));
                assert!(matches!(m1.checked_add(neg), Ok(z) if z == Money::new(0, c1)));
            }
            (Err(err), None) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
            _ => unreachable!(),
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn arithmetic_and_valued_laws() {
        let p1: u8 = kani::any();
        let p2: u8 = kani::any();
        kani::assume(p1 <= 4 && p2 <= 4);
        if let (Ok(c1), Ok(c2)) = (Currency::new("AAA", p1), Currency::new("BBB", p2)) {
            verify_arithmetic_and_isolation(c1, c2);
        } else {
            unreachable!();
        }
        assert!(matches!(Currency::new("AAA", 5), Err(err) if is_rule(err, Refusal::BAD_CURRENCY)));

        let Ok(xts) = Currency::new("XTS", 2) else {
            unreachable!();
        };
        let rate_u: i64 = kani::any();
        let sample: i8 = kani::any();
        kani::assume(rate_u > 0);
        if let Ok(rate) = Rate::from_e8(rate_u) {
            let amt = Money::new(i64::from(sample), xts);
            match Valued::at(amt, rate, xts) {
                Ok(v) => {
                    assert!(rate == Rate::ONE && v.amount() == amt && v.base() == amt);
                }
                Err(err) => {
                    assert!(rate != Rate::ONE && is_rule(err, Refusal::BAD_RATE));
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn allocation_conservation_laws() {
        let Ok(c1) = Currency::new("XTS", 2) else {
            unreachable!();
        };
        let total: i8 = kani::any();
        let w0: u8 = kani::any();
        let w1: u8 = kani::any();
        kani::assume((-32..=32).contains(&total) && w0 <= 4 && w1 <= 4);
        let weights = [u64::from(w0), u64::from(w1)];
        let sum_w = i128::from(w0) + i128::from(w1);
        let money = Money::new(i64::from(total), c1);
        if sum_w == 0 {
            assert!(matches!(money.allocate(&weights), Err(err) if is_rule(err, Refusal::NO_WEIGHTS)));
        } else if let Ok(parts) = money.allocate(&weights) {
            assert_eq!(parts.len(), 2);
            let mut sum_parts: i128 = 0;
            for (part, &w) in parts.iter().zip(&weights) {
                assert_eq!(part.currency(), c1);
                sum_parts += i128::from(part.minor());
                if w == 0 {
                    assert_eq!(part.minor(), 0);
                }
                let gap = i128::from(part.minor()) * sum_w - i128::from(total) * i128::from(w);
                assert!(gap.abs() < sum_w);
            }
            assert_eq!(sum_parts, i128::from(total));
            if w0 == w1
                && total > 0
                && let [p0, p1] = parts.as_slice()
            {
                assert!(p0.minor() >= p1.minor());
            }
        } else {
            unreachable!();
        }
    }
}
