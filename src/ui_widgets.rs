use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

/// Windy ASR 다크 테마 컬러 팔레트 (첨부 UI 시안 기반)
pub struct Theme;

impl Theme {
    pub const BG_ROOT: Color32 = Color32::from_rgb(16, 20, 27); // #10141B
    pub const BG_PANEL: Color32 = Color32::from_rgb(21, 26, 35); // #151A23
    pub const BG_CARD: Color32 = Color32::from_rgb(27, 34, 45); // #1B222D
    pub const BG_INPUT: Color32 = Color32::from_rgb(24, 30, 41); // #181E29
    pub const BG_HOVER: Color32 = Color32::from_rgb(35, 44, 58); // #232C3A
    pub const BORDER: Color32 = Color32::from_rgb(38, 48, 64); // #263040
    pub const BORDER_LIGHT: Color32 = Color32::from_rgb(52, 65, 86); // #344156

    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(237, 242, 247); // #EDF2F7
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(156, 170, 190); // #9CAABE
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(104, 118, 140); // #68768C

    pub const TEAL: Color32 = Color32::from_rgb(26, 194, 179); // #1AC2B3
    pub const TEAL_HOVER: Color32 = Color32::from_rgb(38, 212, 196);
    pub const TEAL_DIM: Color32 = Color32::from_rgb(20, 92, 92);

    pub const EMERALD: Color32 = Color32::from_rgb(34, 197, 138); // #22C58A
    pub const EMERALD_BG: Color32 = Color32::from_rgb(18, 48, 42);
    pub const EMERALD_BORDER: Color32 = Color32::from_rgb(30, 102, 82);

    pub const CORAL: Color32 = Color32::from_rgb(220, 82, 82); // #DC5252
    pub const CORAL_DIM: Color32 = Color32::from_rgb(92, 42, 46);

    pub const BLUE: Color32 = Color32::from_rgb(96, 165, 250);
    pub const BLUE_BG: Color32 = Color32::from_rgb(23, 39, 64);
    pub const BLUE_BORDER: Color32 = Color32::from_rgb(46, 82, 132);

    pub const RED_TEXT: Color32 = Color32::from_rgb(248, 113, 113);
    pub const RED_BG: Color32 = Color32::from_rgb(56, 24, 29);
    pub const RED_BORDER: Color32 = Color32::from_rgb(120, 46, 54);

    pub const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
    pub const AMBER_BORDER: Color32 = Color32::from_rgb(138, 98, 28);
}

/// 앱 전역 다크 테마 Visuals / Spacing 적용
pub fn apply_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();

    visuals.dark_mode = true;
    visuals.panel_fill = Theme::BG_ROOT;
    visuals.window_fill = Theme::BG_PANEL;
    visuals.faint_bg_color = Theme::BG_CARD;
    visuals.extreme_bg_color = Theme::BG_INPUT;
    visuals.code_bg_color = Theme::BG_CARD;
    visuals.override_text_color = Some(Theme::TEXT_PRIMARY);

    visuals.window_stroke = Stroke::new(1.0_f32, Theme::BORDER);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(26, 194, 179, 55);
    visuals.selection.stroke = Stroke::new(1.0_f32, Theme::TEAL);

    // Non-interactive widgets
    visuals.widgets.noninteractive.bg_fill = Theme::BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = Theme::BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Theme::BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Theme::TEXT_SECONDARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    // Inactive interactive widgets (ComboBox, Button 등)
    visuals.widgets.inactive.bg_fill = Theme::BG_INPUT;
    visuals.widgets.inactive.weak_bg_fill = Theme::BG_INPUT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Theme::BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Theme::TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    // Hovered
    visuals.widgets.hovered.bg_fill = Theme::BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = Theme::BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Theme::BORDER_LIGHT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    // Active / Pressed
    visuals.widgets.active.bg_fill = Theme::BG_HOVER;
    visuals.widgets.active.weak_bg_fill = Theme::BG_HOVER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Theme::TEAL);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    // Open ComboBox
    visuals.widgets.open.bg_fill = Theme::BG_HOVER;
    visuals.widgets.open.weak_bg_fill = Theme::BG_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, Theme::TEAL);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.combo_height = 240.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.bar_inner_margin = 4.0;
    style.spacing.scroll.floating = true;

    ctx.set_style(style);
}

/// 모던 iOS/macOS 스타일 토글 스위치 (부드러운 애니메이션 포함)
pub fn toggle_switch(ui: &mut Ui, on: &mut bool, active_color: Color32) -> Response {
    let desired_size = Vec2::new(36.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let radius = rect.height() * 0.5;
        let off_bg = Color32::from_rgb(42, 51, 67);
        let track_color = lerp_color(off_bg, active_color, how_on);

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(radius as u8), track_color);

        if !*on {
            painter.rect_stroke(
                rect,
                CornerRadius::same(radius as u8),
                Stroke::new(1.0_f32, Theme::BORDER_LIGHT),
                egui::StrokeKind::Inside,
            );
        }

        let knob_radius = radius - 2.5;
        let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let knob_center = Pos2::new(knob_x, rect.center().y);
        painter.circle_filled(knob_center, knob_radius, Color32::WHITE);
    }

    response
}

/// 둥근 알약(Pill) 뱃지 (선택적 상태 점 포함)
pub fn pill_badge(
    ui: &mut Ui,
    text: &str,
    bg: Color32,
    border: Color32,
    text_color: Color32,
    dot_color: Option<Color32>,
    font_size: f32,
) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if let Some(dot) = dot_color {
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 3.2, dot);
                }
                ui.label(
                    egui::RichText::new(text)
                        .size(font_size)
                        .color(text_color)
                        .strong(),
                );
            });
        });
}

/// 커스텀 다크 청록 슬라이더 (채워진 트랙 + 흰색 원형 노브)
pub fn teal_slider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> Response {
    let width = ui.available_width().max(80.0);
    let desired_size = Vec2::new(width, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click_and_drag());

    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(f32::EPSILON);

    let pad_x = 7.0;
    let track_left = rect.left() + pad_x;
    let track_right = rect.right() - pad_x;
    let track_w = (track_right - track_left).max(1.0);

    if (response.dragged() || response.clicked()) && response.interact_pointer_pos().is_some() {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let new_val = min + t * span;
            if (*value - new_val).abs() > 1e-4 {
                *value = new_val;
                response.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let t = ((*value - min) / span).clamp(0.0, 1.0);
        let center_y = rect.center().y;
        let knob_x = track_left + t * track_w;

        let painter = ui.painter();

        // 배경 트랙
        let bg_track = Rect::from_min_max(
            Pos2::new(track_left, center_y - 2.0),
            Pos2::new(track_right, center_y + 2.0),
        );
        painter.rect_filled(bg_track, CornerRadius::same(2), Color32::from_rgb(38, 47, 63));

        // 채워진 청록 트랙
        let fill_track = Rect::from_min_max(
            Pos2::new(track_left, center_y - 2.0),
            Pos2::new(knob_x, center_y + 2.0),
        );
        painter.rect_filled(fill_track, CornerRadius::same(2), Theme::TEAL);

        // 노브 (호버/드래그 시 살짝 확대)
        let knob_r = if response.hovered() || response.dragged() {
            7.0
        } else {
            6.0
        };
        let knob_center = Pos2::new(knob_x, center_y);
        painter.circle_filled(knob_center, knob_r + 1.5, Color32::from_rgba_unmultiplied(26, 194, 179, 50));
        painter.circle_filled(knob_center, knob_r, Color32::from_rgb(225, 244, 245));
    }

    response
}

/// 실시간 오디오 주파수 스펙트럼 비주얼라이저 카드 (32밴드 실제 dB 분석 + 눈금)
pub fn audio_waveform_card(ui: &mut Ui, bands: &[f32], rms_db: f32, is_running: bool) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(17, 22, 30))
        .stroke(Stroke::new(1.0_f32, Theme::BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            let width = ui.available_width();
            let wave_h = 48.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, wave_h), Sense::hover());

            if ui.is_rect_visible(rect) {
                let painter = ui.painter();
                let bar_count = bands.len().max(1);
                let gap = 3.5;
                let bar_w = ((rect.width() - gap * (bar_count as f32 - 1.0)) / bar_count as f32)
                    .clamp(2.5, 5.5);
                let total_w = bar_count as f32 * bar_w + (bar_count as f32 - 1.0) * gap;
                let start_x = rect.center().x - total_w * 0.5;
                let mid_y = rect.center().y;
                let max_half_h = rect.height() * 0.48;

                // 중앙 미세 기준선
                painter.line_segment(
                    [
                        Pos2::new(start_x, mid_y),
                        Pos2::new(start_x + total_w, mid_y),
                    ],
                    Stroke::new(1.0_f32, Color32::from_rgb(30, 38, 52)),
                );

                for (i, &val) in bands.iter().enumerate() {
                    let amp = if is_running {
                        val.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };

                    // 인위적 타원 엔벨로프 없이 실제 대역 에너지 그대로 표시
                    let half_h = if amp < 0.02 {
                        1.8
                    } else {
                        (amp * max_half_h).max(2.5)
                    };

                    let x = start_x + i as f32 * (bar_w + gap);
                    let bar_rect = Rect::from_min_max(
                        Pos2::new(x, mid_y - half_h),
                        Pos2::new(x + bar_w, mid_y + half_h),
                    );

                    let color = if !is_running || amp < 0.02 {
                        Color32::from_rgb(40, 52, 68)
                    } else if amp > 0.78 {
                        Color32::from_rgb(92, 236, 224)
                    } else if amp > 0.40 {
                        Color32::from_rgb(30, 194, 184)
                    } else {
                        Color32::from_rgb(34, 134, 148)
                    };

                    painter.rect_filled(bar_rect, CornerRadius::same(2), color);
                }
            }

            ui.add_space(4.0);
            // 주파수/dB 정보 행
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("85Hz")
                        .size(10.0)
                        .color(Theme::TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let db_text = if is_running && rms_db > -59.5 {
                        format!("{:.0} dB", rms_db)
                    } else {
                        "-∞ dB".to_string()
                    };
                    ui.label(
                        egui::RichText::new(db_text)
                            .size(10.0)
                            .monospace()
                            .color(if is_running && rms_db > -36.0 {
                                Theme::TEAL
                            } else {
                                Theme::TEXT_MUTED
                            }),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("6.8kHz")
                            .size(10.0)
                            .color(Theme::TEXT_MUTED),
                    );
                });
            });
        });
}

/// 둥근 아웃라인 액션 버튼 (텍스트 복사, 기록 비우기 등)
pub fn outline_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .size(12.5)
            .color(Theme::TEXT_PRIMARY),
    )
    .fill(Theme::BG_CARD)
    .stroke(Stroke::new(1.0_f32, Theme::BORDER_LIGHT))
    .corner_radius(CornerRadius::same(6))
    .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn)
}

/// 미니 사각 아이콘 버튼 (헤더 우측 보조 컨트롤)
pub fn icon_square_button(ui: &mut Ui, symbol: &str, tooltip: &str) -> Response {
    let btn = egui::Button::new(
        egui::RichText::new(symbol)
            .size(13.0)
            .color(Theme::TEXT_SECONDARY),
    )
    .fill(Theme::BG_CARD)
    .stroke(Stroke::new(1.0_f32, Theme::BORDER))
    .corner_radius(CornerRadius::same(6))
    .min_size(Vec2::new(28.0, 28.0));
    ui.add(btn).on_hover_text(tooltip)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t) as u8,
        (a.g() as f32 * inv + b.g() as f32 * t) as u8,
        (a.b() as f32 * inv + b.b() as f32 * t) as u8,
        (a.a() as f32 * inv + b.a() as f32 * t) as u8,
    )
}
