use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_RATE: Self = Self::Rule("a rate is above zero, and one between a currency and itself");
}

/// An exchange rate in fixed point with eight places, above zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rate(i64);

impl Rate {
    /// The rate of a currency to itself.
    pub const ONE: Self = Self(Self::SCALE);
    /// The fixed-point scale: one is this many units.
    pub const SCALE: i64 = 100_000_000;

    pub fn from_e8(units: i64) -> Result<Self, Refusal> {
        if units > 0 {
            Ok(Self(units))
        } else {
            Err(Refusal::BAD_RATE)
        }
    }

    pub fn e8(self) -> i64 {
        self.0
    }
}

/// A hundredth of a percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BasisPoints(pub u32);

impl BasisPoints {
    /// The scale: a whole is this many basis points.
    pub const WHOLE: u32 = 10_000;
}

/// A count of units in fixed point with four places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Quantity(pub i64);

impl Quantity {
    /// The fixed-point scale: one unit is this many.
    pub const SCALE: i64 = 10_000;
}

pub(crate) fn div_round(numerator: i128, denominator: i128) -> Result<i64, Refusal> {
    let quotient = numerator.checked_div(denominator).ok_or(Refusal::OVERFLOW)?;
    let remainder = numerator.checked_rem(denominator).ok_or(Refusal::OVERFLOW)?;
    let away = remainder.unsigned_abs().saturating_mul(2) >= denominator.unsigned_abs();
    let rounded = if away {
        quotient + numerator.signum() * denominator.signum()
    } else {
        quotient
    };
    i64::try_from(rounded).map_err(|_| Refusal::OVERFLOW)
}

impl Shape for Quantity {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::integer("int64", 0).scaled(Quantity::SCALE))
    }
}

#[cfg(kani)]
pub(crate) fn is_rule(got: Refusal, want: Refusal) -> bool {
    match (got, want) {
        (Refusal::Rule(a), Refusal::Rule(b)) => a.len() == b.len() && a.as_bytes().first() == b.as_bytes().first(),
        _ => false,
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    fn verify_overflow_boundary(base: i128, delta: i8) {
        let n = base + i128::from(delta);
        let res = div_round(n, 2);
        let exact_half = n / 2 + if n % 2 != 0 { n.signum() } else { 0 };
        match (res, i64::try_from(exact_half)) {
            (Ok(got), Ok(want)) => assert_eq!(got, want),
            (Err(err), Err(_)) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
            _ => unreachable!(),
        }
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn div_round_and_rate_laws() {
        let units: i64 = kani::any();
        match Rate::from_e8(units) {
            Ok(rate) => {
                assert!(units > 0 && rate.e8() == units);
            }
            Err(err) => {
                assert!(units <= 0 && is_rule(err, Refusal::BAD_RATE));
            }
        }
        assert_eq!(Rate::ONE.e8(), Rate::SCALE);

        let n: i8 = kani::any();
        let d: i8 = kani::any();
        match div_round(i128::from(n), 0) {
            Err(err) => {
                assert!(is_rule(err, Refusal::OVERFLOW));
            }
            Ok(_) => unreachable!(),
        }
        kani::assume(d > 0 && d <= 16);
        let n128 = i128::from(n);
        let d128 = i128::from(d);
        if let Ok(q) = div_round(n128, d128) {
            let diff = i128::from(q) * d128 - n128;
            assert!(diff.abs() * 2 <= d128);
            if diff.abs() * 2 == d128 {
                assert_eq!(diff.signum(), n128.signum());
            }
            assert!(matches!(div_round(-n128, d128), Ok(neg) if neg == -q));
        } else {
            unreachable!();
        }
        assert!(matches!(div_round(0, d128), Ok(0)));

        let delta: i8 = kani::any();
        kani::assume((-3..=3).contains(&delta));
        verify_overflow_boundary(i128::from(i64::MAX) * 2, delta);
        verify_overflow_boundary(i128::from(i64::MIN) * 2, delta);
    }
}
