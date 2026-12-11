//! PERT effort estimates shared by batches and tasks.

use serde::{Deserialize, Serialize};

/// An optimistic/realistic/pessimistic estimate with its weighted value.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffortEstimate {
    pub optimistic: f64,
    pub realistic: f64,
    pub pessimistic: f64,
    pub weighted: f64,
}

impl EffortEstimate {
    #[must_use]
    pub fn from_parts(optimistic: f64, realistic: f64, pessimistic: f64) -> Self {
        let weighted = (optimistic + 4.0 * realistic + pessimistic) / 6.0;
        Self {
            optimistic,
            realistic,
            pessimistic,
            weighted,
        }
    }

    pub fn recompute(&mut self) {
        self.weighted = (self.optimistic + 4.0 * self.realistic + self.pessimistic) / 6.0;
    }

    #[must_use]
    pub fn is_valid(&self) -> bool {
        if ![
            self.optimistic,
            self.realistic,
            self.pessimistic,
            self.weighted,
        ]
        .iter()
        .all(|value| value.is_finite() && *value >= 0.0)
        {
            return false;
        }
        if !(self.optimistic <= self.realistic && self.realistic <= self.pessimistic) {
            return false;
        }
        let expected = (self.optimistic + 4.0 * self.realistic + self.pessimistic) / 6.0;
        // A finite part can still make the PERT sum overflow; an infinite
        // tolerance would then accept any finite weighted value.
        if !expected.is_finite() {
            return false;
        }
        let tolerance = 1e-9 * expected.abs().max(1.0);
        (self.weighted - expected).abs() <= tolerance
    }
}

#[cfg(test)]
mod tests {
    use super::EffortEstimate;

    #[test]
    fn pert_weighting_and_validation() {
        let estimate = EffortEstimate::from_parts(8_000.0, 12_000.0, 20_000.0);
        assert!((estimate.weighted - 12_666.666_666_666_666).abs() < 0.001);
        assert!(estimate.is_valid());
        assert!(!EffortEstimate::from_parts(-1.0, 1.0, 1.0).is_valid());
        let mut forged = EffortEstimate::from_parts(1.0, 2.0, 3.0);
        forged.weighted = 0.0;
        assert!(!forged.is_valid());
    }

    #[test]
    fn contradictory_pert_ordering_is_rejected() {
        let mut estimate = EffortEstimate::from_parts(5.0, 3.0, 10.0);
        estimate.recompute();
        assert!(!estimate.is_valid());
        estimate.optimistic = 1.0;
        estimate.recompute();
        assert!(estimate.is_valid());
    }

    #[test]
    fn overflowing_parts_cannot_pass_with_a_finite_weighted() {
        let mut estimate = EffortEstimate {
            optimistic: 1.0e308,
            realistic: 1.0e308,
            pessimistic: 1.0e308,
            weighted: 1.0,
        };
        assert!(!estimate.is_valid());
        estimate.weighted = 0.0;
        assert!(!estimate.is_valid());
    }
}
