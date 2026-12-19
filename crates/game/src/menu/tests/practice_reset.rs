use super::*;

#[test]
fn full_leaves_the_loop_on_the_same_card_then_play_uses_the_whole_chart() {
    let mut d = Driver::new();
    d.click(Act::Play);
    let song = d.fe.song;
    let difficulty = Difficulty::Hard;
    let file = d.fe.replay_file(d.fe.songs[song].id, difficulty);
    d.fe.set_saved_replay(&file);
    for act in [Act::Diff(difficulty), Act::Mods, Act::NoFail, Act::Tempo, Act::Section] {
        d.click(act);
    }
    let l = d.fe.layout();
    assert_no_collisions(l, "practice with replay");
    let replay = l.buttons[l.find(Act::WatchBest).unwrap()].rect;
    let reset = l.buttons[l.find(Act::ResetPractice).unwrap()].rect;
    for b in l.buttons.iter().filter(|b| b.rect.y == BOTTOM_ROW_Y) {
        assert!(b.content().icon.is_some(), "{}", b.text);
        assert!(b.rect.hh >= 0.035 && b.rect.hw >= 0.13);
    }
    d.take();
    d.click(Act::ResetPractice);
    assert_eq!(d.take(), vec![Command::Preview(Some(song))]);
    let l = d.fe.layout();
    assert_eq!(l.button_at(reset.x, reset.y), None);
    assert_eq!(l.buttons[l.find(Act::WatchBest).unwrap()].rect, replay);
    assert_eq!(l.buttons[l.find(Act::Start).unwrap()].text, "PLAY");
    d.click(Act::Start);
    assert_eq!(d.fe.run_modifier(), Modifier::Mirror);
    assert_eq!(d.take(), vec![Command::Preview(None), Command::StartSong { song, difficulty, no_fail: true, speed_pct: 100, section: None }]);
}

#[test]
fn full_only_restarts_the_preview_for_a_section() {
    for act in [Act::Tempo, Act::Section] {
        let mut d = Driver::new();
        d.click(Act::Play);
        assert!(d.fe.layout().find(Act::ResetPractice).is_none());
        d.click(act);
        d.take();
        d.click(Act::ResetPractice);
        assert_eq!((d.fe.speed_pct, d.fe.section), (100, 0));
        assert!(d.fe.layout().find(Act::ResetPractice).is_none());
        assert_eq!(d.take(), if act == Act::Section { vec![Command::Preview(Some(d.fe.song))] } else { vec![] });
    }
}

#[test]
fn one_life_relights_when_full_restores_the_song() {
    let mut d = Driver::new();
    for act in [Act::Play, Act::Section, Act::Mods, Act::Mods, Act::Mods] {
        d.click(act);
    }
    let look = |l: &Layout<Act>| l.buttons[l.find(Act::Mods).unwrap()].look;
    assert_eq!(d.fe.chosen_modifier(), Modifier::OneLife);
    assert_eq!(look(d.fe.layout()), ButtonLook::Normal);
    d.click(Act::ResetPractice);
    assert_eq!(look(d.fe.layout()), ButtonLook::Selected);
    d.click(Act::Start);
    assert_eq!(d.fe.run_modifier(), Modifier::OneLife);
}

#[test]
fn jump_previews_and_loops_the_last_section_at_the_chosen_speed() {
    let mut d = Driver::new();
    for act in [Act::Play, Act::Tempo, Act::Section] {
        d.click(act);
    }
    let song = d.fe.song;
    let last = d.fe.sections(song).len() - 1;
    d.take();
    d.click(Act::JumpSection(last));
    assert_eq!(d.take(), vec![Command::Preview(Some(song))]);
    assert_eq!(d.fe.section, last + 1);
    d.click(Act::Start);
    assert!(d.take().contains(&Command::StartSong { song, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 90, section: Some(last as u8) }));
}

#[test]
fn every_practice_grid_fits_and_marks_the_chosen_section() {
    let mut fe = FrontEnd::new(Profile::default(), crate::catalogue::songs());
    for song in 0..fe.songs.len() {
        fe.song = song;
        fe.songs[song].unlock_stars = 0;
        let secs = fe.sections(song);
        for selected in 0..=secs.len() {
            fe.section = selected;
            let l = fe.select_layout();
            assert_no_collisions(&l, fe.songs[song].title);
            for i in 0..secs.len() {
                let cell = l.find(Act::JumpSection(i));
                assert_eq!(cell.is_some(), selected != 0);
                if let Some(j) = cell {
                    let b = &l.buttons[j];
                    assert_eq!(b.look == ButtonLook::Selected, selected == i + 1);
                    let px = b.content().text.1;
                    assert!(px >= ui::SMALL_PX && b.rect.hh >= 0.035);
                    assert!(crate::font::text_width(&b.text) as f32 * px + 0.012 <= b.rect.hw * 2.0);
                }
            }
        }
    }
}
