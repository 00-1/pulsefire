//! One drum kit per song (GAME_DESIGN §8), so that no two neighbours on the
//! setlist share a kick. All are the same three voices in `synth`.

use crate::synth::Instr;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kit {
    /// The kick falls from the sum of the two to the first, Hz.
    pub kick_hz: [f32; 2],
    /// Time constants of that fall and of the kick itself, seconds.
    pub kick_fall: f32,
    pub kick_decay: f32,
    /// Level of the beater.
    pub kick_click: f32,
    /// The snare's drum: pitch in Hz and level.
    pub snare_hz: f32,
    pub snare_tone: f32,
    /// The band its wires rattle in, Hz, and for how long, seconds.
    pub snare_band: [f32; 2],
    pub snare_decay: f32,
    /// What lies below this is taken out of the hats, Hz.
    pub hat_hz: f32,
    /// How long they ring next to the first kit's.
    pub hat_len: f32,
    /// Evens out the level of the kick, the snare and the hats.
    pub gain: [f32; 3],
}

const PLAIN: Kit = Kit {
    kick_hz: [45.0, 115.0],
    kick_fall: 0.035,
    kick_decay: 0.19,
    kick_click: 0.35,
    snare_hz: 185.0,
    snare_tone: 0.5,
    snare_band: [1200.0, 7000.0],
    snare_decay: 0.11,
    hat_hz: 6500.0,
    hat_len: 1.0,
    gain: [1.0; 3],
};

/// By number: [`number`].
const KITS: [(&str, Kit); 13] = [
    ("first-light", PLAIN),
    // Felt beater, glassy rim.
    ("glasswork", Kit { kick_hz: [52.0, 70.0], kick_decay: 0.15, kick_click: 0.15, snare_hz: 260.0, snare_tone: 0.6, snare_band: [2200.0, 9000.0], snare_decay: 0.08, hat_hz: 8000.0, hat_len: 0.8, gain: [1.13, 1.13, 1.57], ..PLAIN }),
    // Hammer and anvil.
    ("ember-relay", Kit { kick_hz: [48.0, 160.0], kick_decay: 0.17, kick_click: 0.6, snare_hz: 160.0, snare_tone: 0.6, snare_band: [900.0, 5000.0], snare_decay: 0.14, hat_hz: 5500.0, gain: [1.05, 1.09, 0.81], ..PLAIN }),
    ("static-bloom", Kit { kick_hz: [50.0, 100.0], kick_fall: 0.028, kick_decay: 0.16, snare_hz: 210.0, hat_hz: 7200.0, hat_len: 0.9, gain: [1.09, 1.00, 1.23], ..PLAIN }),
    // Paper skins.
    ("lantern-drift", Kit { kick_hz: [43.0, 60.0], kick_decay: 0.25, kick_click: 0.12, snare_hz: 150.0, snare_tone: 0.65, snare_band: [900.0, 4500.0], snare_decay: 0.08, hat_hz: 7600.0, hat_len: 0.7, gain: [0.87, 1.37, 1.55], ..PLAIN }),
    // Dry and tight.
    ("copper-circuit", Kit { kick_hz: [56.0, 140.0], kick_fall: 0.02, kick_decay: 0.11, kick_click: 0.38, snare_hz: 220.0, snare_band: [1800.0, 8000.0], snare_decay: 0.06, hat_hz: 8200.0, hat_len: 0.65, gain: [1.31, 1.27, 1.84], ..PLAIN }),
    // Long and low.
    ("undertow", Kit { kick_hz: [42.0, 95.0], kick_fall: 0.045, kick_decay: 0.3, kick_click: 0.25, snare_hz: 170.0, snare_band: [900.0, 6000.0], snare_decay: 0.16, hat_hz: 5800.0, hat_len: 1.2, gain: [0.80, 0.94, 0.78], ..PLAIN }),
    // Pistons.
    ("parallax-engine", Kit { kick_hz: [50.0, 200.0], kick_fall: 0.024, kick_decay: 0.14, kick_click: 0.5, snare_hz: 200.0, snare_tone: 0.65, snare_band: [1400.0, 9000.0], snare_decay: 0.12, hat_hz: 7000.0, hat_len: 0.8, gain: [1.16, 0.87, 1.26], ..PLAIN }),
    // A marching band: round bass drum, high field snare.
    ("moth-parade", Kit { kick_hz: [60.0, 55.0], kick_fall: 0.03, kick_decay: 0.17, kick_click: 0.25, snare_hz: 280.0, snare_tone: 0.35, snare_band: [1800.0, 9000.0], snare_decay: 0.15, hat_hz: 6000.0, hat_len: 1.1, gain: [1.06, 0.88, 0.85], ..PLAIN }),
    // Heard through a small set.
    ("salt-radio", Kit { kick_hz: [47.0, 80.0], kick_decay: 0.22, kick_click: 0.1, snare_hz: 140.0, snare_tone: 0.6, snare_band: [800.0, 3500.0], snare_decay: 0.12, hat_hz: 5000.0, hat_len: 0.8, gain: [0.93, 1.40, 0.82], ..PLAIN }),
    ("second-wind", Kit { kick_hz: [46.0, 130.0], kick_decay: 0.2, kick_click: 0.4, snare_hz: 195.0, snare_band: [1100.0, 8000.0], snare_decay: 0.13, hat_hz: 6800.0, hat_len: 1.1, gain: [0.97, 0.85, 1.02], ..PLAIN }),
    // A fast breakbeat needs short drums.
    ("night-courier", Kit { kick_hz: [53.0, 150.0], kick_fall: 0.022, kick_decay: 0.12, kick_click: 0.38, snare_hz: 235.0, snare_tone: 0.6, snare_band: [1500.0, 9000.0], snare_decay: 0.1, hat_hz: 7600.0, hat_len: 0.75, gain: [1.25, 0.96, 1.49], ..PLAIN }),
    // Toy drum and brushes.
    ("tin-carousel", Kit { kick_hz: [58.0, 45.0], kick_decay: 0.14, kick_click: 0.12, snare_hz: 300.0, snare_tone: 0.12, snare_band: [2000.0, 6000.0], snare_decay: 0.18, hat_hz: 9000.0, hat_len: 0.9, gain: [1.17, 1.09, 1.84], ..PLAIN }),
];

/// The number of `song`'s kit. Drum events carry it where others have a pitch.
pub fn number(song: &str) -> usize {
    KITS.iter().position(|k| k.0 == song).unwrap_or(0)
}

/// The kit a drum event asks for, the plain one if there is none.
pub(crate) fn of(event_freq: f32) -> &'static Kit {
    KITS.get(event_freq as usize).map_or(&PLAIN, |k| &k.1)
}

/// The instruments a kit shapes.
pub fn is_drum(i: Instr) -> bool {
    matches!(i, Instr::Kick | Instr::Snare | Instr::Hat | Instr::OpenHat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::CATALOGUE;
    use crate::synth::{Patch, Voice};

    const RATE: usize = 48_000;

    fn hit(kit: usize, i: Instr) -> Vec<f32> {
        let mut v = Voice::default();
        v.start(Patch::Instr(i), kit as f32, 1.0, 0.1, 0.0, 0.5, 1);
        let mut buf = vec![0.0; 2 * RATE * 2];
        v.render_add(&mut buf, 1.0 / RATE as f32);
        assert!(!v.active, "{i:?} of kit {kit} rings on");
        buf.chunks(2).map(|f| f[0]).collect()
    }

    fn rms_db(x: &[f32]) -> f32 {
        10.0 * (x.iter().map(|s| s * s).sum::<f32>()).log10()
    }

    #[test]
    fn every_song_has_a_kit_of_its_own() {
        assert_eq!(KITS.len(), CATALOGUE.len());
        for (n, spec) in CATALOGUE.iter().enumerate() {
            assert_eq!(number(spec.id), n, "{}", spec.id);
            let (a, b) = (&KITS[n].1, &KITS[(n + 1) % KITS.len()].1);
            assert!(a.kick_decay / b.kick_decay > 1.04 || b.kick_decay / a.kick_decay > 1.04, "{} and the next share a kick", spec.id);
            assert!(a.snare_hz != b.snare_hz, "{} and the next share a snare", spec.id);
            let song = crate::song::Song::generate(*spec);
            for e in song.compile(RATE as u32) {
                if matches!(e.patch, Patch::Instr(i) if is_drum(i)) {
                    assert_eq!(e.freq, n as f32, "{}", spec.id);
                }
            }
        }
        assert_eq!(of(220.0), &PLAIN);
    }

    #[test]
    fn kits_differ_in_tone_but_not_in_level() {
        let mut uneven = Vec::new();
        for (i, limit) in [(Instr::Kick, 0.5), (Instr::Snare, 0.5), (Instr::Hat, 0.5), (Instr::OpenHat, 0.5)] {
            let plain = rms_db(&hit(0, i));
            for (n, (id, _)) in KITS.iter().enumerate() {
                let x = hit(n, i);
                let off = rms_db(&x) - plain;
                if off.abs() > limit {
                    uneven.push(format!("{id} {i:?}: {off:+.2} dB"));
                }
                let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(peak < 1.0, "{id} {i:?} peaks at {peak}");
            }
        }
        assert!(uneven.is_empty(), "{uneven:#?}");
    }
}
