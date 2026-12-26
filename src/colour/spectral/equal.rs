//! # Equal spectra: Std n
//!
//! **Std n** is the spectrum whose spectral power per unit wavelength is proportional to λ⁻ⁿ. "Equal" in one description of light is Std n in another, because each change of description multiplies by one power of λ: energy to photons divides by the photon energy hc/λ (one power), per nanometre to per log-wavelength multiplies by dλ/d(ln λ) = λ (one power), and per nanometre to per hertz multiplies by |dλ/dν| = λ²/c (two powers).
//!
//! | n | Name | Flat in | Also flat in |
//! |---|------|---------|--------------|
//! | 0 | **Std E** | energy per nm | (CIE Illuminant E; VSF RGB's white) |
//! | 1 | **Std Q** | photons per nm | energy per log-wavelength |
//! | 2 | **Std H** | energy per Hz | photons per log-wavelength (astronomy's AB reference) |
//! | 3 | **Std 3** | photons per Hz | (X-ray astronomy's photon index 0) |
//!
//! The n is an exponent, not a name, so it is lowercase: Std 0 is Std E. The full definition, the colours and why each one is useful are in `colour.md`, "Equal Spectra: Std n".

use super::constants::{LMS2VSF_RGB, LMS_2000_10DEG_1NM};

/// Std E: flat energy per nanometre (CIE Illuminant E). VSF RGB's white.
pub const STD_E: u32 = 0;

/// Std Q: flat photon count per nanometre, the same light as flat energy per log-wavelength. The reference for detectors that count quanta.
pub const STD_Q: u32 = 1;

/// Std H: flat energy per hertz, the same light as flat photon count per log-wavelength. The spectrum astronomy's AB magnitudes are defined against (Oke & Gunn 1983).
pub const STD_H: u32 = 2;

/// Std 3: flat photon count per hertz (per unit photon energy). X-ray astronomy's photon index 0. No letter of its own.
pub const STD_3: u32 = 3;

/// Wavelength at which a Std n spectrum is 1 when it is given a scale: 560 nm, where the CIE normalises relative spectral power distributions.
pub const STD_N_REFERENCE_NM: f64 = 560.;

/// Relative spectral power per nanometre of Std n at `nm`: (560 / nm)ⁿ, so 1 at 560 nm for every n. Std n is defined by its shape alone; the 560 nm normalisation is the CIE's convention for relative spectra, used only when a number is wanted.
pub fn std_n(n: u32, nm: f64) -> f64 {
    // A product, not powi: powi is std-only and this module builds without std.
    let r = STD_N_REFERENCE_NM / nm;
    (0..n).fold(1., |a, _| a * r)
}

/// Linear VSF RGB of Std n, scaled so green is 1, under the Stockman & Sharpe 2000 10° fundamentals VSF RGB is defined with. Colorimetric: no adaptation, the light as the observer sees it next to VSF white (Std E, which gives 1, 1, 1). The sum runs over the 1 nm table, 390 to 830 nm.
pub fn std_n_vsf_rgb(n: u32) -> [f32; 3] {
    let s = &LMS_2000_10DEG_1NM;
    let mut lms = [0f64; 3];
    for i in 0..s.num_samples() {
        let p = std_n(n, s.start_nm as f64 + i as f64 * s.spacing_nm as f64);
        for c in 0..3 {
            lms[c] += s.data[3 * i + c] as f64 * p;
        }
    }
    // LMS2VSF_RGB is column-major: column j is cone j's contribution to R, G and B.
    let mut rgb = [0f64; 3];
    for r in 0..3 {
        for j in 0..3 {
            rgb[r] += LMS2VSF_RGB[3 * j + r] as f64 * lms[j];
        }
    }
    [(rgb[0] / rgb[1]) as f32, 1., (rgb[2] / rgb[1]) as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours `colour.md` publishes for the four named spectra, to the three places it prints.
    #[test]
    fn the_published_colours() {
        let table = [
            (STD_E, [1., 1., 1.]),
            (STD_Q, [0.927, 1., 1.230]),
            (STD_H, [0.866, 1., 1.518]),
            (STD_3, [0.819, 1., 1.882]),
        ];
        for (n, want) in table {
            let got = std_n_vsf_rgb(n);
            for c in 0..3 {
                assert!((got[c] - want[c]).abs() < 0.0005, "Std {n} channel {c}: {} against the published {}", got[c], want[c]);
            }
        }
    }

    #[test]
    fn every_std_n_is_one_at_the_reference() {
        for n in 0..4 {
            assert_eq!(std_n(n, STD_N_REFERENCE_NM), 1.);
        }
    }
}
