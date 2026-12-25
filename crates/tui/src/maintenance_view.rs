use arch_helper_core::MaintenanceKind;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

use crate::maintenance::{index, label, Maintenance, Status};
use crate::state::command_text;
use crate::view::panel;

pub fn draw(frame: &mut Frame<'_>, area: Rect, app: &Maintenance, list: &mut ListState) {
    let sections = Layout::vertical([
        Constraint::Length(6),
        Constraint::Min(5),
        Constraint::Length(4),
    ])
    .split(area);
    let mut summary = Vec::new();
    for kind in MaintenanceKind::ALL {
        let (text, color) = match &app.statuses[index(kind)] {
            Status::Scanning => ("Taranıyor...".to_owned(), Color::Yellow),
            Status::Ready(summary) => (summary.clone(), Color::Green),
            Status::Failed(_) => ("Hata".to_owned(), Color::Red),
        };
        summary.push(Line::from(Span::styled(
            format!("{}: {text}", label(kind)),
            Style::default().fg(color),
        )));
    }
    frame.render_widget(
        Paragraph::new(summary).block(panel("Bakım durumu")),
        sections[0],
    );

    let panes = if sections[1].width >= 75 {
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(sections[1])
    } else {
        Layout::vertical([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(sections[1])
    };
    let rows: Vec<_> = app
        .items
        .iter()
        .map(|item| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("[{}] ", label(item.kind)),
                    Style::default().fg(Color::Cyan),
                ),
                Span::raw(item.title.as_str()),
            ]))
        })
        .collect();
    list.select(if rows.is_empty() {
        None
    } else {
        Some(app.cursor)
    });
    frame.render_stateful_widget(
        List::new(rows)
            .block(panel("Bakım öğeleri"))
            .highlight_style(
                Style::default()
                    .bg(Color::DarkGray)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("› "),
        panes[0],
        list,
    );

    let mut details = Vec::new();
    if let Some(item) = app.current() {
        details.push(item.title.clone());
        details.push(item.description.clone());
        if let Some(action) = app.action() {
            details.push(format!(
                "Eylem {}/{} · {}",
                app.action_index + 1,
                item.actions.len(),
                action.label
            ));
            details.push(format!("Komut: {}", command_text(&action.command, true)));
        } else {
            details.push("Kullanılabilir eylem yok.".into());
        }
    } else {
        for kind in MaintenanceKind::ALL {
            if let Status::Failed(error) = &app.statuses[index(kind)] {
                details.push(format!("{}: {error}", label(kind)));
            }
        }
        if details.is_empty() {
            details.push("Gösterilecek bakım öğesi yok.".into());
        }
    }
    frame.render_widget(
        Paragraph::new(details.join("\n"))
            .block(panel("Ayrıntılar"))
            .wrap(Wrap { trim: false }),
        panes[1],
    );
    frame.render_widget(
        Paragraph::new(
            app.message.as_deref().unwrap_or(
                "↑/↓ veya j/k gezin  a eylem değiştir  Enter/u onayla\nr tara  e hatalar  1 güncellemeler",
            ),
        )
        .block(panel("Tuşlar"))
        .wrap(Wrap { trim: true }),
        sections[2],
    );

    if app.errors_open {
        let popup = crate::view::centered(area, 80, 65);
        frame.render_widget(Clear, popup);
        let errors: Vec<_> = MaintenanceKind::ALL
            .into_iter()
            .filter_map(|kind| match &app.statuses[index(kind)] {
                Status::Failed(error) => Some(format!("{}: {error}", label(kind))),
                _ => None,
            })
            .collect();
        let text = if errors.is_empty() {
            "Tarama hatası yok.".to_owned()
        } else {
            errors.join("\n\n")
        };
        frame.render_widget(
            Paragraph::new(text)
                .block(panel("Bakım hataları · Esc kapat"))
                .wrap(Wrap { trim: false }),
            popup,
        );
    }

    if let Some(action) = &app.popup {
        let popup = crate::view::centered(area, 80, 45);
        frame.render_widget(Clear, popup);
        let text = format!(
            "y / Enter onayla · n / Esc iptal · ↑/↓ kaydır\n\n{}\n\n{}",
            action.label,
            command_text(&action.command, false)
        );
        frame.render_widget(
            Paragraph::new(text)
                .block(panel("Bakım eylemini onayla"))
                .wrap(Wrap { trim: false })
                .scroll((app.popup_scroll, 0)),
            popup,
        );
    }
}
