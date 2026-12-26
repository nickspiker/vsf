//! An entry's magnitude, factored out of its matrix (`idt/fields.md`, "Proposed additions — 2026-09-22", implemented 2026-10-20): `sensitivities`, `peaks_nm`, `gain_refs` and `units` travel together, a Relative entry's unit is reflectance and an Absolute entry's is quanta (photons, since 2026-12-26), and an entry without a scale keeps the v9 meaning (the matrix carries magnitude).

use vsf::spectral_image::{ColourProfile, EntryScale, IdtClass, PlaneLayout, ProfileEntry, ProfileTier, SpectralChannel, Transfer, Unit};
use vsf::types::BitPackedTensor;
use vsf::visual::{Plane, Visual};

fn entry(class: IdtClass, scale: Option<EntryScale>) -> ProfileEntry {
    ProfileEntry { matrix: [0.7, 0.2, 0.1, 0.1, 0.8, 0.1, 0.0, 0.1, 0.9], source: "magic9".into(), class, tier: ProfileTier::Unit, illuminant: 21, transfer: Transfer::Linear, scale }
}

fn round_trip(entries: Vec<ProfileEntry>) -> Result<ColourProfile, String> {
    let ch = |n: &str| SpectralChannel { name: n.into(), curve: None };
    let plane = Plane::sensor("b0", "s0", 1, 1, vec![ch("R"), ch("G"), ch("B")], PlaneLayout::Planar, vec![0.; 3], vec![4095.; 3], BitPackedTensor::pack(12, vec![3, 1, 1], &[1u16, 2, 3]));
    let profile = ColourProfile { target: "vsf_rgb".into(), entries, dng_colormatrix: [None, None], patches: None, cal: None };
    let bytes = Visual::still(plane, None, Some(profile), &[]).write()?;
    Visual::read(&bytes).map_err(|e| e.to_string()).map(|v| v.characterization.unwrap())
}

#[test]
fn a_scaled_entry_round_trips_beside_one_without() {
    let sc = EntryScale { sensitivity: [0.62, 0.81, 0.47], peak_nm: [0.; 3], gain_ref: 1.0, unit: Unit::Reflectance };
    let back = round_trip(vec![entry(IdtClass::Relative, Some(sc)), entry(IdtClass::Absolute, None)]).unwrap();
    assert_eq!(back.entries[0].scale, Some(sc));
    assert_eq!(back.entries[1].scale, None, "no scale stays no scale: the matrix keeps the v9 meaning");
}

#[test]
fn the_unit_must_fit_the_class() {
    let quanta = EntryScale { sensitivity: [3e16; 3], peak_nm: [600., 530., 460.], gain_ref: 1.0, unit: Unit::Quanta };
    assert!(round_trip(vec![entry(IdtClass::Absolute, Some(quanta))]).is_ok());
    let err = round_trip(vec![entry(IdtClass::Relative, Some(quanta))]).unwrap_err();
    assert!(err.contains("cannot carry unit"), "{err}");
    let reflect = EntryScale { unit: Unit::Reflectance, peak_nm: [0.; 3], ..quanta };
    assert!(round_trip(vec![entry(IdtClass::Creative, Some(reflect))]).is_err(), "a look has no physical scale");
}

/// photon's beam colour entry carries the camera's curve in `transfer`; it must survive a round trip.
#[test]
fn the_transfer_round_trips() {
    let mut e = entry(IdtClass::Absolute, None);
    e.transfer = Transfer::Srgb;
    assert_eq!(round_trip(vec![e]).unwrap().entries[0].transfer, Transfer::Srgb);
}

#[test]
fn units_fail_loud_on_an_unknown_value() {
    assert!(Unit::parse("nits").is_err());
    assert!(Unit::Reflectance.fits(IdtClass::Relative) && !Unit::Reflectance.fits(IdtClass::Absolute));
}

/// An Absolute scale counts photons at each channel's peak, and its energy there is the count times hc/λ, exactly.
#[test]
fn a_photon_count_is_energy_at_its_peak() {
    let sc = EntryScale { sensitivity: [1e18, 2e18, 4e18], peak_nm: [600., 500., 450.], gain_ref: 1.0, unit: Unit::Quanta };
    let j = sc.exposure_joules().unwrap();
    // One photon at 500 nm carries 3.972 89 × 10⁻¹⁹ J.
    for (k, want) in [(0, 1e18 * 3.310_741e-19), (1, 2e18 * 3.972_890e-19), (2, 4e18 * 4.414_324e-19)] {
        assert!((j[k] as f64 / want - 1.).abs() < 1e-6, "channel {k}: {} J·m⁻², not {want}", j[k]);
    }
    assert_eq!(EntryScale { unit: Unit::Reflectance, peak_nm: [0.; 3], ..sc }.exposure_joules(), None);
}

/// A quanta scale must say where its photons are; a reflectance scale has no wavelength.
#[test]
fn the_peaks_must_fit_the_unit() {
    let quanta = EntryScale { sensitivity: [3e16; 3], peak_nm: [600., 0., 460.], gain_ref: 1.0, unit: Unit::Quanta };
    assert!(round_trip(vec![entry(IdtClass::Absolute, Some(quanta))]).unwrap_err().contains("peak_nm"));
    let reflect = EntryScale { sensitivity: [0.5; 3], peak_nm: [600., 530., 460.], gain_ref: 1.0, unit: Unit::Reflectance };
    assert!(round_trip(vec![entry(IdtClass::Relative, Some(reflect))]).unwrap_err().contains("peak_nm"));
}

/// The energy-scaled unit from before 2026-12-26 is refused, never read as photons.
#[test]
fn the_energy_unit_is_refused() {
    let err = Unit::parse("si_radiance").unwrap_err().to_string();
    assert!(err.contains("re-derive"), "{err}");
}
