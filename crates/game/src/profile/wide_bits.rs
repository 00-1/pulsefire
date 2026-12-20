//! A newer build's medal or mission row with a bit above our byte (a 9th
//! modifier or mission) keeps the bits this build knows in play, and keeps
//! the newer bits on the same row through our save.

use super::*;

fn settles(p: &Profile) -> String {
    let saved = p.to_text();
    let again = Profile::parse(&saved).unwrap();
    assert_eq!(&again, p, "{saved}");
    assert_eq!(again.to_text(), saved, "a second save changes no byte");
    saved
}

#[test]
fn a_ninth_medal_bit_does_not_hide_the_medals_we_know() {
    // Before, 258 did not fit a byte: the row went to `extra` whole, so the
    // Fade medal on it counted for nothing here (ROSE, LAUREL, results).
    let p = Profile::parse("pulsefire-profile 1\nmedal glasswork hard 258\nmission glasswork hard 257\n").unwrap();
    assert_eq!(p.medals("glasswork", Difficulty::Hard), Modifier::Fade.medal_bit());
    assert_eq!((p.total_medals(), p.missions("glasswork", Difficulty::Hard), p.total_missions()), (1, 1, 1));
    assert!(p.extra.is_empty(), "{:?}", p.extra);
    let saved = settles(&p);
    assert!(saved.contains("\nmedal glasswork hard 258\n") && saved.contains("\nmission glasswork hard 257\n"), "{saved}");
}

#[test]
fn earning_more_here_keeps_the_newer_bits_on_the_row() {
    let mut p = Profile::parse("pulsefire-profile 1\nmedal glasswork hard 1026 extra-field\nmission glasswork hard 512\n").unwrap();
    assert_eq!(p.add_medals("glasswork", Difficulty::Hard, Modifier::Mirror.medal_bit() | Modifier::Fade.medal_bit()), 1, "only Mirror is new");
    assert_eq!(p.add_missions("glasswork", Difficulty::Hard, 0b100), 0b100);
    assert_eq!((p.total_medals(), p.total_missions()), (2, 1));
    let saved = settles(&p);
    assert!(saved.contains("\nmedal glasswork hard 1027 extra-field\n"), "trailing field stays: {saved}");
    assert!(saved.contains("\nmission glasswork hard 516\n"), "{saved}");
}

#[test]
fn a_row_of_only_newer_bits_counts_nothing_and_stays() {
    let p = Profile::parse("pulsefire-profile 1\nmedal moth-parade easy 256\nmission moth-parade easy 4096\n").unwrap();
    assert_eq!((p.medals("moth-parade", Difficulty::Easy), p.total_medals(), p.total_missions()), (0, 0, 0));
    let saved = settles(&p);
    assert!(saved.contains("\nmedal moth-parade easy 256\n") && saved.contains("\nmission moth-parade easy 4096\n"), "{saved}");
    // A zero row is still not written, and its trailing fields go with it.
    let zero = Profile::parse("pulsefire-profile 1\nmedal moth-parade easy 0 tag\n").unwrap();
    assert!(!zero.to_text().contains("medal") && zero.tails.is_empty(), "{zero:?}");
}

#[test]
fn duplicate_rows_join_whichever_holds_the_newer_bits() {
    for text in ["medal glasswork hard 256\nmedal glasswork hard 1\n", "medal glasswork hard 1\nmedal glasswork hard 512\nmedal glasswork hard 256\n"] {
        let p = Profile::parse(&format!("pulsefire-profile 1\n{text}")).unwrap();
        assert_eq!(p.medals("glasswork", Difficulty::Hard), 1, "{text}");
        let saved = settles(&p);
        let want = if text.contains("512") { 769 } else { 257 };
        assert_eq!(saved.matches("medal ").count(), 1, "{saved}");
        assert!(saved.contains(&format!("\nmedal glasswork hard {want}\n")), "{saved}");
    }
    // Wider than the file's u32 is still damage, as before.
    assert!(Profile::parse("pulsefire-profile 1\nmedal glasswork hard 4294967296\n").is_err());
}
