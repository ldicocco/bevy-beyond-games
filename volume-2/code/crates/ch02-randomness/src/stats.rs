//! Statistics for comparing stochastic simulations: the mean of a set of
//! replications with its confidence interval, Welch's interval for the
//! difference of two means, and an equivalence test (two one-sided tests).
//!
//! Everything is computed by hand, with textbook approximations for the
//! quantiles, so the method stays visible and needs no statistics crate.

// ANCHOR: estimate
/// The mean of `n` independent replications and its sample standard deviation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
}

impl Estimate {
    pub fn of(samples: &[f64]) -> Self {
        let n = samples.len();
        assert!(n >= 2, "an estimate needs at least two replications");
        let mean = samples.iter().sum::<f64>() / n as f64;
        let squares = samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
        Self {
            n,
            mean,
            sd: (squares / (n - 1) as f64).sqrt(),
        }
    }

    /// Standard error of the mean.
    pub fn se(&self) -> f64 {
        self.sd / (self.n as f64).sqrt()
    }

    /// Half-width of the two-sided confidence interval of the mean.
    pub fn half_width(&self, confidence: f64) -> f64 {
        t_quantile(0.5 + confidence / 2.0, (self.n - 1) as f64) * self.se()
    }
}
// ANCHOR_END: estimate

// ANCHOR: difference
/// The difference `b - a` of two means from independent samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difference {
    pub mean: f64,
    pub se: f64,
    /// Welch-Satterthwaite degrees of freedom.
    pub df: f64,
}

impl Difference {
    /// Welch's method: no assumption that both models have the same variance.
    pub fn welch(a: &Estimate, b: &Estimate) -> Self {
        let (va, vb) = (a.se().powi(2), b.se().powi(2));
        let df = (va + vb).powi(2)
            / (va.powi(2) / (a.n - 1) as f64 + vb.powi(2) / (b.n - 1) as f64);
        Self {
            mean: b.mean - a.mean,
            se: (va + vb).sqrt(),
            df,
        }
    }

    /// Paired samples (the same seeds, common random numbers): the mean of
    /// the differences of corresponding replications.
    pub fn paired(differences: &Estimate) -> Self {
        Self {
            mean: differences.mean,
            se: differences.se(),
            df: (differences.n - 1) as f64,
        }
    }

    /// Two-sided confidence interval of the difference.
    pub fn interval(&self, confidence: f64) -> (f64, f64) {
        let half = t_quantile(0.5 + confidence / 2.0, self.df) * self.se;
        (self.mean - half, self.mean + half)
    }

    /// Equivalence test (two one-sided tests at level `alpha`): the models are
    /// declared equivalent if the `1 - 2 alpha` interval lies inside
    /// `[-margin, margin]`.
    pub fn equivalent(&self, margin: f64, alpha: f64) -> bool {
        let (low, high) = self.interval(1.0 - 2.0 * alpha);
        -margin < low && high < margin
    }
}
// ANCHOR_END: difference

// ANCHOR: replications_needed
/// Replications per model for an equivalence test with the given margin,
/// level `alpha` and power, when the true difference is zero and each model's
/// results have standard deviation `sd` (normal approximation).
pub fn replications_needed(sd: f64, margin: f64, alpha: f64, power: f64) -> usize {
    let z = normal_quantile(1.0 - alpha) + normal_quantile(0.5 + power / 2.0);
    (2.0 * (z * sd / margin).powi(2)).ceil() as usize
}
// ANCHOR_END: replications_needed

/// Quantile of the standard normal distribution (Abramowitz and Stegun,
/// 26.2.23; absolute error below 4.5e-4).
pub fn normal_quantile(p: f64) -> f64 {
    assert!(p > 0.0 && p < 1.0, "p = {p} is outside (0, 1)");
    if p < 0.5 {
        return -normal_quantile(1.0 - p);
    }
    let t = (-2.0 * (1.0 - p).ln()).sqrt();
    let numerator = 2.515517 + 0.802853 * t + 0.010328 * t * t;
    let denominator = 1.0 + 1.432788 * t + 0.189269 * t * t + 0.001308 * t * t * t;
    t - numerator / denominator
}

/// Quantile of Student's t distribution with `df` degrees of freedom
/// (Cornish-Fisher expansion, Abramowitz and Stegun, 26.7.5; accurate to
/// about 1e-3 for `df` of 5 and more).
pub fn t_quantile(p: f64, df: f64) -> f64 {
    let x = normal_quantile(p);
    let (x3, x5, x7, x9) = (x.powi(3), x.powi(5), x.powi(7), x.powi(9));
    let g1 = (x3 + x) / 4.0;
    let g2 = (5.0 * x5 + 16.0 * x3 + 3.0 * x) / 96.0;
    let g3 = (3.0 * x7 + 19.0 * x5 + 17.0 * x3 - 15.0 * x) / 384.0;
    let g4 = (79.0 * x9 + 776.0 * x7 + 1482.0 * x5 - 1920.0 * x3 - 945.0 * x) / 92160.0;
    x + g1 / df + g2 / df.powi(2) + g3 / df.powi(3) + g4 / df.powi(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles_match_tables() {
        assert!((normal_quantile(0.975) - 1.959964).abs() < 5e-4);
        assert!((normal_quantile(0.95) - 1.644854).abs() < 5e-4);
        // Student's t from published tables.
        assert!((t_quantile(0.975, 29.0) - 2.045230).abs() < 1e-3);
        assert!((t_quantile(0.95, 29.0) - 1.699127).abs() < 1e-3);
        assert!((t_quantile(0.975, 9.0) - 2.262157).abs() < 2e-3);
    }

    #[test]
    fn estimate_of_a_small_sample() {
        let estimate = Estimate::of(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]);
        assert_eq!(estimate.mean, 5.0);
        assert!((estimate.sd - (32.0f64 / 7.0).sqrt()).abs() < 1e-12);
    }

    #[test]
    fn welch_with_equal_samples_has_pooled_degrees_of_freedom() {
        let a = Estimate {
            n: 30,
            mean: 10.0,
            sd: 2.0,
        };
        let b = Estimate { mean: 11.0, ..a };
        let difference = Difference::welch(&a, &b);
        assert_eq!(difference.mean, 1.0);
        assert!((difference.df - 58.0).abs() < 1e-9);
    }

    #[test]
    #[should_panic(expected = "at least two replications")]
    fn one_replication_is_not_an_estimate() {
        Estimate::of(&[42.0]);
    }

    #[test]
    #[should_panic(expected = "outside (0, 1)")]
    fn a_quantile_needs_a_probability_inside_the_interval() {
        normal_quantile(1.0);
    }

    #[test]
    fn the_normal_quantile_is_symmetric_and_t_approaches_it() {
        assert!((normal_quantile(0.025) + normal_quantile(0.975)).abs() < 1e-12);
        assert!(normal_quantile(0.5).abs() < 5e-4);
        // More degrees of freedom, thinner tails.
        assert!(t_quantile(0.975, 5.0) > t_quantile(0.975, 30.0));
        assert!((t_quantile(0.975, 1e6) - normal_quantile(0.975)).abs() < 1e-5);
    }

    #[test]
    fn the_half_width_is_t_times_the_standard_error() {
        let estimate = Estimate {
            n: 30,
            mean: 60.0,
            sd: 3.0,
        };
        assert!((estimate.se() - 3.0 / 30f64.sqrt()).abs() < 1e-12);
        let expected = t_quantile(0.975, 29.0) * estimate.se();
        assert!((estimate.half_width(0.95) - expected).abs() < 1e-12);
    }

    #[test]
    fn paired_differences_are_one_sample_of_differences() {
        let differences = Estimate {
            n: 10,
            mean: 2.0,
            sd: 1.0,
        };
        let paired = Difference::paired(&differences);
        assert_eq!(paired.mean, 2.0);
        assert_eq!(paired.se, differences.se());
        assert_eq!(paired.df, 9.0);
        let (low, high) = paired.interval(0.95);
        assert!((low + high - 4.0).abs() < 1e-12, "centered on the mean");
        assert!(((high - low) / 2.0 - differences.half_width(0.95)).abs() < 1e-12);
    }

    #[test]
    fn equivalence_needs_the_whole_interval_inside_the_margin() {
        let difference = |mean| Difference {
            mean,
            se: 0.5,
            df: 40.0,
        };
        // The 90 % interval is about the mean +/- 0.84.
        assert!(difference(0.0).equivalent(1.0, 0.05));
        assert!(!difference(0.0).equivalent(0.8, 0.05));
        assert!(!difference(0.5).equivalent(1.0, 0.05));
        assert!(!difference(-0.5).equivalent(1.0, 0.05));
        // A stricter level widens the interval.
        assert!(!difference(0.0).equivalent(1.0, 0.01));
    }

    #[test]
    fn replications_grow_with_the_square_of_sd_over_margin() {
        // z = 1.645 + 1.282: 2 z^2 = 17.1 replications when sd equals the margin.
        assert_eq!(replications_needed(1.0, 1.0, 0.05, 0.8), 18);
        assert_eq!(replications_needed(2.0, 1.0, 0.05, 0.8), 69);
        assert_eq!(replications_needed(1.0, 2.0, 0.05, 0.8), 5);
    }
}
