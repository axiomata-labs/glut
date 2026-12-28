//! The owner's team (`/team`) over its lead's input: the stations of the task under way, and a line for each member —
//! who it is, on what model, what it does and what it cost. A click on one opens it.

use glut_app::squad::{Place, Stage, View};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::agents::{Doing, Mate};
use crate::theme;
use crate::transcript::{clean, cut};

/// The least cells a member's words are given before its model gives way.
const WORDS_ROOM: usize = 16;

/// The band's rows for a team at `width`, `room` rows at most, each with the session a click on it opens: the stations
/// or the team's name first, for they stay where the room is short.
pub fn rows(
    team: &View,
    crew: &[Mate],
    lead: Option<u64>,
    width: usize,
    room: usize,
) -> Vec<(Option<u64>, Line<'static>)> {
    let mut rows = vec![(None, head(team, crew, lead, width))];
    // All of them or none: a team with somebody left out reads as a smaller one.
    if room > team.members.len() {
        let names = team
            .members
            .iter()
            .map(|member| member.part.shown().width());
        let names = names.max().unwrap_or_default();
        rows.extend(team.members.iter().map(|member| {
            let mate = match member.place {
                Place::Here(id) => crew.iter().find(|mate| mate.id == id),
                _ => None,
            };
            let line = line(&member.part.shown(), member.place, mate, names, width);
            (mate.map(|mate| mate.id), line)
        }));
    }
    rows.truncate(room);
    rows
}

/// The stations of a guided team, a free one's name; on the right what everybody cost together.
fn head(team: &View, crew: &[Mate], lead: Option<u64>, width: usize) -> Line<'static> {
    let here = |id: u64| {
        let seated = |member: &glut_app::squad::Member| member.place == Place::Here(id);
        lead == Some(id) || team.members.iter().any(seated)
    };
    let costs = crew.iter().filter(|mate| here(mate.id));
    let cost: f64 = costs.filter_map(|mate| mate.cost).sum();
    let cost = (cost > 0.0).then(|| tr!(crew_total, cost = glut::lang::usd(cost, 4)));
    let mut spans = vec![Span::styled(
        format!(" {}", tr!(squad_title)),
        theme::strong(),
    )];
    let stations = team.stations.iter().map(|(station, stage)| {
        let (mark, style) = match stage {
            Stage::Done => ("✓", theme::quiet()),
            Stage::Now => ("●", theme::glow()),
            Stage::Waits => ("◆", theme::glow()),
            Stage::Skipped => ("–", theme::quiet()),
            Stage::Ahead => ("·", theme::quiet()),
        };
        let mut said = format!("  {mark} {}", station.shown());
        if *stage == Stage::Waits {
            said.push_str(&format!(" ({})", tr!(squad_your_word)));
        }
        Span::styled(said, style)
    });
    let stations: Vec<Span> = stations.collect();
    let taken = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
    if taken(&spans) + taken(&stations) < width {
        spans.extend(stations);
    } else if let Some((station, _)) = team.now() {
        // Too narrow for all: the one the task is at, and which it is.
        let at = team
            .stations
            .iter()
            .position(|(other, _)| *other == station);
        let said = format!(
            "  ● {} {}/{}",
            station.shown(),
            at.unwrap_or_default() + 1,
            team.stations.len()
        );
        spans.push(Span::styled(
            cut(&said, width.saturating_sub(taken(&spans))),
            theme::glow(),
        ));
    }
    if let Some(cost) = cost {
        ends_with(&mut spans, &cost, width);
    }
    Line::from(spans)
}

/// `said` at the right end of the row, where there is room for it.
fn ends_with(spans: &mut Vec<Span<'static>>, said: &str, width: usize) {
    let taken: usize = spans.iter().map(Span::width).sum();
    let free = width.saturating_sub(taken + said.width() + 1);
    if free >= 2 {
        spans.push(Span::raw(" ".repeat(free)));
        spans.push(Span::styled(said.to_owned(), theme::quiet()));
    }
}

/// A member's row, its name as wide as the longest of them.
fn line(
    name: &str,
    place: Place,
    mate: Option<&Mate>,
    names: usize,
    width: usize,
) -> Line<'static> {
    let padded = format!("{name}{}", " ".repeat(names.saturating_sub(name.width())));
    let Some(mate) = mate else {
        let state = match place {
            Place::Empty => tr!(squad_seat_empty),
            Place::Coming | Place::Here(_) => tr!(squad_seat_coming),
        };
        let said = cut(&format!("   ⬡ {padded}  {state}"), width);
        return Line::from(Span::styled(said, theme::quiet()));
    };
    let hue = ratatui::style::Style::default().fg(theme::pane_hue(mate.number));
    let (state, style) = match mate.doing {
        Doing::Asks | Doing::Holds => (tr!(squad_seat_asks).to_owned(), theme::glow()),
        Doing::Works => {
            let does = clean(&mate.does()).replace('\n', " ");
            let works = tr!(agent_works_state).to_owned();
            (if does.is_empty() { works } else { does }, theme::strong())
        }
        Doing::Rests => (tr!(squad_seat_waits).to_owned(), theme::quiet()),
    };
    let cost = mate.cost.filter(|cost| *cost > 0.0);
    let cost = cost
        .map(|cost| glut::lang::usd(cost, 4))
        .unwrap_or_default();
    let mut spans = vec![
        Span::styled("   ⬡ ", hue),
        Span::styled(cut(&padded, width.saturating_sub(5)), theme::strong()),
    ];
    let model = format!("  {}", clean(&mate.model));
    let right = if cost.is_empty() { 0 } else { cost.width() + 3 };
    let taken = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
    if taken(&spans) + model.width() + WORDS_ROOM + right <= width {
        spans.push(Span::styled(model, theme::quiet()));
    }
    let room = width.saturating_sub(taken(&spans) + 2 + right);
    if room > 1 {
        spans.push(Span::styled(format!("  {}", cut(&state, room)), style));
    }
    if !cost.is_empty() {
        ends_with(&mut spans, &cost, width);
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use glut_app::squad::{Member, Part, Station};

    use super::*;

    fn mate(id: u64, doing: Doing) -> Mate {
        Mate {
            id,
            you: false,
            hidden: true,
            name: "builder".into(),
            number: 2,
            role: "all-rounder".into(),
            model: "some/model".into(),
            doing,
            live: "bash cargo test\u{202e}\nand more".into(),
            cost: Some(0.25),
            cache: None,
            working: None,
            looping: None,
            looped: None,
            branch: None,
            says: None,
            subs: Vec::new(),
        }
    }

    fn team() -> View {
        let member = |part, place| Member {
            part,
            name: "n".into(),
            place,
        };
        View {
            stations: vec![
                (Station::Plan, Stage::Done),
                (Station::Tests, Stage::Skipped),
                (Station::Build, Stage::Now),
                (Station::Check, Stage::Ahead),
                (Station::Review, Stage::Ahead),
                (Station::Take, Stage::Ahead),
            ],
            members: vec![
                member(Part::Builder(0), Place::Here(2)),
                member(Part::Reviewer, Place::Here(3)),
                member(Part::Critic, Place::Coming),
            ],
        }
    }

    fn said(rows: &[(Option<u64>, Line)]) -> Vec<String> {
        rows.iter().map(|(_, line)| line.to_string()).collect()
    }

    #[test]
    fn the_band_names_the_stations_and_who_does_what() {
        let crew = [
            mate(1, Doing::Works),
            mate(2, Doing::Works),
            mate(3, Doing::Asks),
            mate(9, Doing::Works),
        ];
        let rows = rows(&team(), &crew, Some(1), 100, 9);
        let text = said(&rows);
        assert_eq!(rows.len(), 4, "{text:#?}");
        let head = &text[0];
        assert!(head.contains("✓ Plan  – Tests  ● Build  · Check"), "{head}");
        assert!(
            head.ends_with("$0.7500 together"),
            "a stranger's is not counted: {head}"
        );
        assert!(
            text[1].contains("Builder") && text[1].contains("some/model  bash cargo test and more"),
            "{text:#?}"
        );
        assert!(text[1].ends_with("$0.2500"), "{text:#?}");
        assert!(text[2].contains(tr!(squad_seat_asks)), "{text:#?}");
        assert!(text[3].contains(tr!(squad_seat_coming)), "{text:#?}");
        let opens: Vec<Option<u64>> = rows.iter().map(|(id, _)| *id).collect();
        assert_eq!(opens, [None, Some(2), Some(3), None]);
    }

    #[test]
    fn with_little_room_the_station_stays_and_no_row_is_wider_than_the_pane() {
        let crew = [mate(1, Doing::Rests), mate(2, Doing::Works)];
        for width in [8, 20, 34, 50, 80] {
            for (_, line) in rows(&team(), &crew, Some(1), width, 9) {
                assert!(line.width() <= width, "{width}: {line}");
            }
        }
        let narrow = said(&rows(&team(), &crew, Some(1), 34, 9));
        assert!(narrow[0].contains("● Build 3/6"), "{narrow:#?}");
        assert!(!narrow[1].contains("some/model"), "{narrow:#?}");
        // Three members and the head need four rows: with fewer only the head is there.
        assert_eq!(rows(&team(), &crew, Some(1), 80, 3).len(), 1);
        assert!(rows(&team(), &crew, Some(1), 80, 0).is_empty());
    }
}
