//! Parts of the picture left out to read their GPU cost on the headset:
//! `adb shell setprop debug.pulsefire.skip land,sky,glow` (any of them), then
//! restart. The targets and panels are always drawn.

use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Skip {
    /// The land and what moves on it.
    pub land: bool,
    /// The sky with its weather and stars.
    pub sky: bool,
    /// Everything that adds light: beams, sparks, halos.
    pub glow: bool,
}

impl Skip {
    /// From the property. Words it does not know are ignored; the log says
    /// what was understood.
    pub fn from_property(value: &[u8]) -> Skip {
        let has = |word: &str| value.split(|b| matches!(b, b',' | b' ')).any(|w| w.eq_ignore_ascii_case(word.as_bytes()));
        Skip { land: has("land"), sky: has("sky"), glow: has("glow") }
    }
}

impl fmt::Display for Skip {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut any = false;
        for (word, on) in [("land", self.land), ("sky", self.sky), ("glow", self.glow)] {
            if on {
                write!(f, "{}{word}", if any { "," } else { "" })?;
                any = true;
            }
        }
        if any { Ok(()) } else { f.write_str("nothing") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_part_is_skipped_alone_and_the_log_reads_back() {
        let one = |v: &str| Skip::from_property(v.as_bytes());
        assert_eq!(one("land"), Skip { land: true, ..Skip::default() });
        assert_eq!(one("sky"), Skip { sky: true, ..Skip::default() });
        assert_eq!(one("Glow"), Skip { glow: true, ..Skip::default() });
        assert_eq!(one("glow, land"), Skip { land: true, sky: false, glow: true });
        for v in ["", "off", "none", "landsky"] {
            assert_eq!(one(v), Skip::default(), "{v}");
        }
        assert_eq!(one("").to_string(), "nothing");
        for v in ["land", "sky,glow", "land,sky,glow"] {
            assert_eq!(one(v).to_string(), v);
        }
    }
}
