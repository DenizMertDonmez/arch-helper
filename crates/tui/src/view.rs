use arch_helper_core::UpdateManager;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

use crate::state::{
    command_text, index, label, tag, App, DiffState, NewsStatus, ScanStatus, SOURCES,
};

pub(crate) fn panel(title: &str) -> Block<'_> {
    Block::default().title(title).borders(Borders::ALL)
}

pub fn draw(
    frame: &mut Frame<'_>,
    tab: crate::maintenance::Tab,
    app: &App,
    manager: &UpdateManager,
    maintenance: &crate::maintenance::Maintenance,
    list: &mut ListState,
) {
    let sections =
        Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).split(frame.area());
    let selected = match tab {
        crate::maintenance::Tab::Updates => 0,
        crate::maintenance::Tab::Maintenance => 1,
    };
    let tabs = ratatui::widgets::Tabs::new(["[1] Güncellemeler", "[2] Sistem Bakımı"])
        .select(selected)
        .highlight_style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .block(panel("Sekmeler · ←/→ veya Shift+Tab"));
    frame.render_widget(tabs, sections[0]);
    match tab {
        crate::maintenance::Tab::Updates => draw_updates(frame, sections[1], app, manager, list),
        crate::maintenance::Tab::Maintenance => {
            crate::maintenance_view::draw(frame, sections[1], maintenance, list)
        }
    }
}

fn draw_updates(
    frame: &mut Frame<'_>,
    area: Rect,
    app: &App,
    manager: &UpdateManager,
    list: &mut ListState,
) {
    let sections = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(5),
        Constraint::Length(4),
    ])
    .split(area);
    let mut summary = Vec::new();
    for pair in SOURCES.chunks(3) {
        let mut spans = Vec::new();
        for source in pair {
            let (status, color) = match &app.statuses[index(*source)] {
                ScanStatus::Scanning => ("Taranıyor...".to_owned(), Color::Yellow),
                ScanStatus::Ready(count) => (format!("Hazır ({count})"), Color::Green),
                ScanStatus::Skipped => ("Atlandı".to_owned(), Color::DarkGray),
                ScanStatus::Failed(_) => ("Hata".to_owned(), Color::Red),
            };
            spans.push(Span::styled(
                format!(" {}: {status}  ", label(*source)),
                Style::default().fg(color),
            ));
        }
        summary.push(Line::from(spans));
    }
    let (news_text, news_color) = match &app.news {
        NewsStatus::Disabled => ("Kapalı".to_owned(), Color::DarkGray),
        NewsStatus::Scanning => ("Taranıyor...".to_owned(), Color::Yellow),
        NewsStatus::Ready(items) => {
            let critical = app.critical_news().len();
            if critical > 0 {
                (format!("{critical} kritik haber · h ile oku"), Color::Red)
            } else {
                (format!("{} haber · kritik yok", items.len()), Color::Green)
            }
        }
        NewsStatus::Failed(_) => ("Hata (e: ayrıntı)".to_owned(), Color::Red),
    };
    summary.push(Line::from(Span::styled(
        format!(" Arch Linux haberleri: {news_text}"),
        Style::default().fg(news_color),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(summary)).block(panel("Kaynaklar")),
        sections[0],
    );

    let body = sections[1];
    let panes = if body.width >= 75 {
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).split(body)
    } else {
        Layout::vertical([Constraint::Percentage(62), Constraint::Percentage(38)]).split(body)
    };
    let rows = app.visible();
    let items: Vec<ListItem<'_>> = rows
        .iter()
        .map(|item| {
            let mark = if app.is_selected(item) { "[x]" } else { "[ ]" };
            let old = item.current_version.as_deref().unwrap_or("?");
            let new = item.new_version.as_deref().unwrap_or("?");
            ListItem::new(Line::from(vec![
                Span::raw(format!("{mark} ")),
                Span::styled(
                    format!("[{}] ", tag(item.source)),
                    Style::default().fg(Color::Cyan),
                ),
                Span::raw(format!("{}  {old} -> {new}", item.name)),
            ]))
        })
        .collect();
    let filter = app.filter.map_or("Tümü", label);
    let title = format!("Güncellemeler · {filter} · {}", rows.len());
    list.select(if rows.is_empty() {
        None
    } else {
        Some(app.cursor)
    });
    frame.render_stateful_widget(
        List::new(items)
            .block(panel(&title))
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
        details.push(format!("Paket: {}", item.name));
        details.push(format!("Kaynak: {}", label(item.source)));
        details.push(format!(
            "Sürüm: {} -> {}",
            item.current_version.as_deref().unwrap_or("?"),
            item.new_version.as_deref().unwrap_or("?")
        ));
        if let Some(provider) = manager
            .providers()
            .iter()
            .find(|p| p.name() == tag(item.source))
        {
            if let Some(origin) = provider.item_origin(item) {
                details.push(format!("GitHub: {origin}"));
            }
            let command = provider.build_update_command(std::slice::from_ref(item));
            if !command.is_noop() {
                details.push(format!("Komut: {}", command_text(&command, true)));
            }
        }
        details.push(format!("Kimlik: {}", item.id));
        if item.source == arch_helper_core::PackageSource::Pacman {
            details.push(
                "Pacman seçimi tüm paketleri kapsar. Arch tam sistem yükseltmesi gerektirir."
                    .into(),
            );
        }
        if item.source == arch_helper_core::PackageSource::Aur {
            details.push("d: değişen betik dosyaları farkını göster".into());
        }
    } else {
        details.push("Henüz görüntülenecek paket yok.".into());
        for source in SOURCES {
            if let ScanStatus::Failed(error) = &app.statuses[index(source)] {
                details.push(format!("{}: {error}", label(source)));
            }
        }
    }
    frame.render_widget(
        Paragraph::new(details.join("\n"))
            .block(panel("Ayrıntılar"))
            .wrap(Wrap { trim: false }),
        panes[1],
    );

    let help = app.message.as_deref().unwrap_or(
        "↑/↓ veya j/k gezin  Space seç  a tümü  Tab filtre\nr tara  h haberler  d fark  e hatalar  Enter/u güncelle  q çık",
    );
    frame.render_widget(
        Paragraph::new(help)
            .block(panel("Tuşlar"))
            .wrap(Wrap { trim: true }),
        sections[2],
    );

    if app.errors_open {
        let popup = centered(area, 80, 65);
        frame.render_widget(Clear, popup);
        let mut errors: Vec<_> = SOURCES
            .iter()
            .filter_map(|source| match &app.statuses[index(*source)] {
                ScanStatus::Failed(error) => Some(format!("{}: {error}", label(*source))),
                _ => None,
            })
            .collect();
        if let NewsStatus::Failed(error) = &app.news {
            errors.push(format!("Arch haberleri: {error}"));
        }
        let text = if errors.is_empty() {
            "Tarama hatası yok.".to_owned()
        } else {
            errors.join("\n\n")
        };
        frame.render_widget(
            Paragraph::new(text)
                .block(panel("Tarama hataları · Esc kapat"))
                .wrap(Wrap { trim: false }),
            popup,
        );
    }
    if let Some(plan) = &app.popup {
        let popup = centered(area, 85, 80);
        frame.render_widget(Clear, popup);
        let mut text = vec![
            "y / Enter onayla  ·  n / Esc iptal  ·  ↑/↓ kaydır".to_owned(),
            "Komutlar sırayla çalıştırılacak.".to_owned(),
            String::new(),
        ];
        match &app.news {
            NewsStatus::Failed(error) => {
                text.push(format!("Kritik haber denetimi başarısız: {error}"));
                text.push(String::new());
            }
            NewsStatus::Ready(_) => {
                let critical = app.critical_news();
                if !critical.is_empty() {
                    text.push("Kritik Arch Linux haberleri (güncellemeden önce okuyun):".into());
                    for item in &critical {
                        text.push(format!("• {} — {}", item.title, item.link));
                    }
                    text.push(String::new());
                }
            }
            NewsStatus::Disabled | NewsStatus::Scanning => {}
        }
        for command in plan {
            text.push(format!("{}:", label(command.source)));
            text.push(command_text(&command.spec, false));
            text.push(String::new());
        }
        text.push("y / Enter onayla  ·  n / Esc iptal  ·  ↑/↓ kaydır".into());
        frame.render_widget(
            Paragraph::new(text.join("\n"))
                .block(panel("Güncellemeleri onayla"))
                .wrap(Wrap { trim: false })
                .scroll((app.popup_scroll, 0)),
            popup,
        );
    }
    if app.news_open {
        let popup = centered(area, 85, 80);
        frame.render_widget(Clear, popup);
        frame.render_widget(
            Paragraph::new(news_popup_text(&app.news))
                .block(panel("Arch Linux haberleri · ↑/↓ kaydır · Esc kapat"))
                .wrap(Wrap { trim: false })
                .scroll((app.news_scroll, 0)),
            popup,
        );
    }
    if let Some(diff) = &app.diff {
        let popup = centered(area, 90, 85);
        frame.render_widget(Clear, popup);
        let (title, text) = match diff {
            DiffState::Loading => (
                format!("AUR betik farkı · {}", app.diff_title),
                "Değişen betik dosyaları getiriliyor...".to_owned(),
            ),
            DiffState::Ready(text) => (
                format!(
                    "AUR betik farkı · {} · ↑/↓ kaydır · Esc kapat",
                    app.diff_title
                ),
                text.clone(),
            ),
            DiffState::Failed(error) => (
                format!("AUR betik farkı · {} · Esc kapat", app.diff_title),
                format!("Fark alınamadı: {error}"),
            ),
        };
        frame.render_widget(
            Paragraph::new(text)
                .block(panel(&title))
                .wrap(Wrap { trim: false })
                .scroll((app.diff_scroll, 0)),
            popup,
        );
    }
}

fn news_popup_text(news: &NewsStatus) -> String {
    match news {
        NewsStatus::Disabled => "Haber denetimi kapalı (config: news.enabled = false).".into(),
        NewsStatus::Scanning => "Arch Linux haberleri taranıyor...".into(),
        NewsStatus::Failed(error) => format!("Haberler denetlenemedi: {error}"),
        NewsStatus::Ready(items) => {
            let mut lines = Vec::new();
            for item in items {
                let mark = if item.critical {
                    "[KRİTİK]"
                } else {
                    "[bilgi]"
                };
                lines.push(format!("{mark} {}", item.title));
                if let Some(published) = &item.published {
                    lines.push(format!("Yayın: {published}"));
                }
                lines.push(item.link.clone());
                if !item.summary.is_empty() {
                    lines.push(item.summary.clone());
                }
                lines.push(String::new());
            }
            if lines.is_empty() {
                "Haber bulunamadı.".into()
            } else {
                lines.join("\n")
            }
        }
    }
}

pub(crate) fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let vertical = Layout::vertical([
        Constraint::Percentage((100 - height) / 2),
        Constraint::Percentage(height),
        Constraint::Min(0),
    ])
    .split(area);
    Layout::horizontal([
        Constraint::Percentage((100 - width) / 2),
        Constraint::Percentage(width),
        Constraint::Min(0),
    ])
    .split(vertical[1])[1]
}
