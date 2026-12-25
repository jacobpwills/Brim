use crate::metrics::{
    format_bytes, format_total_gb, HealthLevel, MemoryHistory, MemorySnapshot,
};
use crate::processes::AppMemoryEntry;
use crate::thermal::format_temp;
use crate::ui::charts::{
    health_rgb, BrimLogoView, CategoryDotView, DotKind, FlippedView, GlassCardView, HealthPillView,
    HoverPillButton, MiniAppBarView, SparklineView, StackedMemoryBarView,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{sel, AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSCellImagePosition, NSColor, NSFont, NSFontAttributeName, NSFontWeightBold,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName,
    NSImage, NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSTextAlignment,
    NSTextField, NSViewController, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

pub const POPOVER_WIDTH: f64 = 316.0;
pub const POPOVER_HEIGHT: f64 = 460.0;
pub const TOP_APPS_ROWS: usize = 5;

struct AppRow {
    name_label: Retained<NSTextField>,
    count_label: Retained<NSTextField>,
    bar: Retained<MiniAppBarView>,
    value_label: Retained<NSTextField>,
}

pub struct PopoverContent {
    pub controller: Retained<NSViewController>,
    pub display_button: Retained<HoverPillButton>,
    login_button: Retained<HoverPillButton>,
    used_big_label: Retained<NSTextField>,
    total_label: Retained<NSTextField>,
    temp_icon: Option<Retained<NSImageView>>,
    temp_label: Retained<NSTextField>,
    available_label: Retained<NSTextField>,
    pressure_label: Retained<NSTextField>,
    health_pill: Retained<HealthPillView>,
    health_label: Retained<NSTextField>,
    stacked_bar: Retained<StackedMemoryBarView>,
    sparkline: Retained<SparklineView>,
    app_val: Retained<NSTextField>,
    wired_val: Retained<NSTextField>,
    compressed_val: Retained<NSTextField>,
    cached_val: Retained<NSTextField>,
    swap_val: Retained<NSTextField>,
    free_val: Retained<NSTextField>,
    app_rows: Vec<AppRow>,
}

impl PopoverContent {
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        let pad = 14.0;
        let card_w = POPOVER_WIDTH - pad * 2.0; // 288pt
        let card_pad = 12.0;
        let card_inner_w = card_w - card_pad * 2.0; // 264pt

        let full_rect = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(POPOVER_WIDTH, POPOVER_HEIGHT),
        );

        let effect_view = NSVisualEffectView::initWithFrame(mtm.alloc(), full_rect);
        effect_view.setMaterial(NSVisualEffectMaterial::Popover);
        effect_view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect_view.setState(NSVisualEffectState::Active);

        let root = FlippedView::new(mtm, full_rect);
        effect_view.addSubview(&root);

        // SAFETY: AppKit static font weight constants.
        let (w_reg, w_med, w_semi, w_bold) = unsafe {
            (
                NSFontWeightRegular,
                NSFontWeightMedium,
                NSFontWeightSemibold,
                NSFontWeightBold,
            )
        };

        let font_title = NSFont::systemFontOfSize_weight(12.5, w_semi);
        let font_pill = NSFont::systemFontOfSize_weight(10.5, w_semi);
        let font_hero = NSFont::monospacedDigitSystemFontOfSize_weight(25.0, w_bold);
        let font_total = NSFont::monospacedDigitSystemFontOfSize_weight(13.0, w_reg);
        let font_pct = NSFont::monospacedDigitSystemFontOfSize_weight(19.0, w_semi);
        let font_sub = NSFont::monospacedDigitSystemFontOfSize_weight(11.0, w_reg);
        let font_card_hdr = NSFont::systemFontOfSize_weight(11.0, w_semi);
        let font_caption = NSFont::systemFontOfSize_weight(10.5, w_reg);
        let font_label = NSFont::systemFontOfSize_weight(11.5, w_reg);
        let font_app_name = NSFont::systemFontOfSize_weight(11.5, w_med);
        let font_val = NSFont::monospacedDigitSystemFontOfSize_weight(11.5, w_med);
        let font_count = NSFont::monospacedDigitSystemFontOfSize_weight(10.0, w_reg);

        // ── 1. Top Title Strip with Brim Logo ────────────────────────────────
        let logo = BrimLogoView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 12.0), CGSize::new(20.0, 20.0)),
        );
        root.addSubview(&logo);

        let header_title = make_label(
            mtm,
            "Brim",
            CGRect::new(CGPoint::new(pad + 27.0, 13.5), CGSize::new(100.0, 17.0)),
            &font_title,
            &NSColor::labelColor(),
            NSTextAlignment::Left,
        );
        root.addSubview(&header_title);

        let pill_w = 80.0;
        let pill_h = 20.0;
        let health_pill = HealthPillView::new(
            mtm,
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - pill_w, 12.0),
                CGSize::new(pill_w, pill_h),
            ),
        );
        let health_label = make_label(
            mtm,
            "Healthy",
            CGRect::new(CGPoint::new(17.5, 3.0), CGSize::new(pill_w - 22.0, 14.0)),
            &font_pill,
            &NSColor::labelColor(),
            NSTextAlignment::Left,
        );
        health_pill.addSubview(&health_label);
        root.addSubview(&health_pill);

        // ── 2. Hero Telemetry Card ───────────────────────────────────────────
        let hero_card = GlassCardView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 40.0), CGSize::new(card_w, 142.0)),
        );
        root.addSubview(&hero_card);

        let used_big_label = make_label(
            mtm,
            "-- GB",
            CGRect::new(CGPoint::new(card_pad, 10.0), CGSize::new(112.0, 30.0)),
            &font_hero,
            &NSColor::labelColor(),
            NSTextAlignment::Left,
        );
        hero_card.addSubview(&used_big_label);

        let total_label = make_label(
            mtm,
            "/ -- GB",
            CGRect::new(CGPoint::new(card_pad + 100.0, 20.0), CGSize::new(72.0, 17.0)),
            &font_total,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Left,
        );
        hero_card.addSubview(&total_label);

        let temp_icon = make_sf_symbol("thermometer.medium", 14.5, w_med).map(|icon| {
            let iv = NSImageView::initWithFrame(
                mtm.alloc(),
                CGRect::new(
                    CGPoint::new(card_w - card_pad - 74.0, 17.5),
                    CGSize::new(15.0, 17.0),
                ),
            );
            iv.setImage(Some(&icon));
            iv.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            hero_card.addSubview(&iv);
            iv
        });

        let temp_label = make_label(
            mtm,
            "--°C",
            CGRect::new(
                CGPoint::new(card_w - card_pad - 58.0, 14.0),
                CGSize::new(58.0, 24.0),
            ),
            &font_pct,
            &NSColor::labelColor(),
            NSTextAlignment::Right,
        );
        hero_card.addSubview(&temp_label);

        let available_label = make_label(
            mtm,
            "--% used · -- free",
            CGRect::new(CGPoint::new(card_pad, 42.0), CGSize::new(152.0, 15.0)),
            &font_sub,
            &NSColor::secondaryLabelColor(),
            NSTextAlignment::Left,
        );
        hero_card.addSubview(&available_label);

        let pressure_label = make_label(
            mtm,
            "Pressure: Normal",
            CGRect::new(
                CGPoint::new(card_w - card_pad - 130.0, 42.0),
                CGSize::new(130.0, 15.0),
            ),
            &font_sub,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Right,
        );
        hero_card.addSubview(&pressure_label);

        let stacked_bar = StackedMemoryBarView::new(
            mtm,
            CGRect::new(
                CGPoint::new(card_pad, 64.0),
                CGSize::new(card_inner_w, 8.0),
            ),
        );
        hero_card.addSubview(&stacked_bar);

        let sparkline = SparklineView::new(
            mtm,
            CGRect::new(
                CGPoint::new(card_pad, 82.0),
                CGSize::new(card_inner_w, 48.0),
            ),
        );
        hero_card.addSubview(&sparkline);

        // ── 3. Memory Breakdown Card ─────────────────────────────────────────
        let breakdown_card = GlassCardView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 192.0), CGSize::new(card_w, 82.0)),
        );
        breakdown_card.set_vertical_divider(true);
        root.addSubview(&breakdown_card);

        let col_w = 122.0;
        let left_x = 12.0;
        let right_x = 154.0;

        let app_val = add_breakdown_row(
            mtm,
            &breakdown_card,
            CGRect::new(CGPoint::new(left_x, 11.0), CGSize::new(col_w, 16.0)),
            DotKind::App,
            "App",
            &font_label,
            &font_val,
        );
        let wired_val = add_breakdown_row(
            mtm,
            &breakdown_card,
            CGRect::new(CGPoint::new(right_x, 11.0), CGSize::new(col_w, 16.0)),
            DotKind::Wired,
            "Wired",
            &font_label,
            &font_val,
        );
        let compressed_val = add_breakdown_row(
            mtm,
            &breakdown_card,
            CGRect::new(CGPoint::new(left_x, 33.0), CGSize::new(col_w, 16.0)),
            DotKind::Compressed,
            "Compressed",
            &font_label,
            &font_val,
        );
        let cached_val = add_breakdown_row(
            mtm,
            &breakdown_card,
            CGRect::new(CGPoint::new(right_x, 33.0), CGSize::new(col_w, 16.0)),
            DotKind::Cached,
            "Cached",
            &font_label,
            &font_val,
        );
        let swap_val = add_breakdown_row(
            mtm,
            &breakdown_card,
            CGRect::new(CGPoint::new(left_x, 55.0), CGSize::new(col_w, 16.0)),
            DotKind::Swap,
            "Swap",
            &font_label,
            &font_val,
        );
        let free_val = add_breakdown_row(
            mtm,
            &breakdown_card,
            CGRect::new(CGPoint::new(right_x, 55.0), CGSize::new(col_w, 16.0)),
            DotKind::Available,
            "Available",
            &font_label,
            &font_val,
        );

        // ── 4. Top Apps Card ─────────────────────────────────────────────────
        let apps_card = GlassCardView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 284.0), CGSize::new(card_w, 134.0)),
        );
        apps_card.set_horizontal_divider_y(30.0);
        root.addSubview(&apps_card);

        let top_title = make_label(
            mtm,
            "Top Apps",
            CGRect::new(CGPoint::new(card_pad, 9.5), CGSize::new(100.0, 15.0)),
            &font_card_hdr,
            &NSColor::secondaryLabelColor(),
            NSTextAlignment::Left,
        );
        apps_card.addSubview(&top_title);

        let top_sub = make_label(
            mtm,
            "Footprint",
            CGRect::new(
                CGPoint::new(card_w - card_pad - 80.0, 10.0),
                CGSize::new(80.0, 14.0),
            ),
            &font_caption,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Right,
        );
        apps_card.addSubview(&top_sub);

        let mut app_rows = Vec::with_capacity(TOP_APPS_ROWS);
        for i in 0..TOP_APPS_ROWS {
            let y = 37.0 + (i as f64) * 18.5;

            let name_label = make_label(
                mtm,
                "",
                CGRect::new(CGPoint::new(card_pad, y), CGSize::new(124.0, 15.0)),
                &font_app_name,
                &NSColor::labelColor(),
                NSTextAlignment::Left,
            );
            name_label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            apps_card.addSubview(&name_label);

            let count_label = make_label(
                mtm,
                "",
                CGRect::new(CGPoint::new(card_pad + 125.0, y + 1.0), CGSize::new(26.0, 14.0)),
                &font_count,
                &NSColor::tertiaryLabelColor(),
                NSTextAlignment::Right,
            );
            apps_card.addSubview(&count_label);

            let bar = MiniAppBarView::new(
                mtm,
                CGRect::new(CGPoint::new(card_pad + 157.0, y + 5.5), CGSize::new(48.0, 4.0)),
            );
            apps_card.addSubview(&bar);

            let value_label = make_label(
                mtm,
                "",
                CGRect::new(
                    CGPoint::new(card_w - card_pad - 54.0, y),
                    CGSize::new(54.0, 15.0),
                ),
                &font_val,
                &NSColor::labelColor(),
                NSTextAlignment::Right,
            );
            apps_card.addSubview(&value_label);

            app_rows.push(AppRow {
                name_label,
                count_label,
                bar,
                value_label,
            });
        }

        // ── 5. Borderless Hover-Pill Footer ──────────────────────────────────
        let footer_y = 425.0;
        let footer_h = 26.0;

        let display_button = make_footer_button(
            mtm,
            CGRect::new(CGPoint::new(pad, footer_y), CGSize::new(74.0, footer_h)),
            " Display",
            "slider.horizontal.3",
            false,
            target,
            sel!(openDisplayMenu:),
        );
        root.addSubview(&display_button);

        let login_button = make_footer_button(
            mtm,
            CGRect::new(
                CGPoint::new(pad + 78.0, footer_y),
                CGSize::new(114.0, footer_h),
            ),
            " At Login",
            "circle",
            false,
            target,
            sel!(toggleLogin:),
        );
        login_button.setToolTip(Some(&NSString::from_str("Launch Brim automatically at login")));
        root.addSubview(&login_button);

        let activity_button = make_footer_button(
            mtm,
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - 88.0, footer_y),
                CGSize::new(28.0, footer_h),
            ),
            "",
            "waveform.path.ecg",
            false,
            target,
            sel!(openActivityMonitor:),
        );
        activity_button.setImagePosition(NSCellImagePosition::ImageOnly);
        activity_button.setToolTip(Some(&NSString::from_str("Open Activity Monitor")));
        root.addSubview(&activity_button);

        let quit_button = make_footer_button(
            mtm,
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - 56.0, footer_y),
                CGSize::new(56.0, footer_h),
            ),
            " Quit",
            "power",
            true,
            target,
            sel!(quitApp:),
        );
        root.addSubview(&quit_button);

        let controller = NSViewController::new(mtm);
        controller.setView(&effect_view);

        Self {
            controller,
            display_button,
            login_button,
            used_big_label,
            total_label,
            temp_icon,
            temp_label,
            available_label,
            pressure_label,
            health_pill,
            health_label,
            stacked_bar,
            sparkline,
            app_val,
            wired_val,
            compressed_val,
            cached_val,
            swap_val,
            free_val,
            app_rows,
        }
    }

    pub fn sync_login_button(&self, enabled: bool) {
        // SAFETY: AppKit static constants.
        let (w_med, font_key, color_key) = unsafe {
            (
                NSFontWeightMedium,
                NSFontAttributeName,
                NSForegroundColorAttributeName,
            )
        };
        let font = NSFont::systemFontOfSize_weight(11.0, w_med);
        let text_color = if enabled {
            NSColor::labelColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        let icon_tint = if enabled {
            NSColor::systemGreenColor()
        } else {
            NSColor::tertiaryLabelColor()
        };
        let symbol = if enabled {
            "checkmark.circle.fill"
        } else {
            "circle"
        };
        let attrs = NSDictionary::from_slices(
            &[font_key, color_key],
            &[
                font.as_ref() as &AnyObject,
                text_color.as_ref() as &AnyObject,
            ],
        );
        let ns_title = NSString::from_str(" Launch at Login");
        // SAFETY: `attrs` maps AppKit keys to valid `NSFont` and `NSColor` instances.
        let attr_title = unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &ns_title,
                Some(&attrs),
            )
        };
        self.login_button.setAttributedTitle(&attr_title);
        self.login_button.setContentTintColor(Some(&icon_tint));
        if let Some(icon) = make_sf_symbol(symbol, 11.0, w_med) {
            self.login_button.setImage(Some(&icon));
            self.login_button
                .setImagePosition(NSCellImagePosition::ImageLeft);
        }
    }

    pub fn update(
        &self,
        snap: &MemorySnapshot,
        history: &MemoryHistory,
        top_apps: &[AppMemoryEntry],
        temp_fahrenheit: bool,
    ) {
        let used_str = format_bytes(snap.used_bytes);
        let total_str = format!("/ {}", format_total_gb(snap.total_bytes));
        let pct = snap.used_percent.round() as u32;
        let avail_str = format!("{pct}% used · {} free", format_bytes(snap.free_bytes));
        let pressure_str = format!("Pressure: {}", snap.kernel_pressure.label());

        self.used_big_label
            .setStringValue(&NSString::from_str(&used_str));
        self.used_big_label.sizeToFit();
        let used_w = self.used_big_label.frame().size.width.max(44.0);
        self.used_big_label.setFrame(CGRect::new(
            CGPoint::new(12.0, 10.0),
            CGSize::new(used_w, 30.0),
        ));

        self.total_label
            .setStringValue(&NSString::from_str(&total_str));
        self.total_label
            .setFrameOrigin(CGPoint::new(12.0 + used_w + 4.0, 20.0));

        let temp_str = snap.cpu_temp_c.map_or_else(
            || "--°".to_string(),
            |t| format_temp(t, temp_fahrenheit),
        );
        self.temp_label
            .setStringValue(&NSString::from_str(&temp_str));
        self.temp_label.sizeToFit();
        let temp_w = self.temp_label.frame().size.width.max(36.0);
        let card_right = (POPOVER_WIDTH - 28.0) - 12.0;
        self.temp_label.setFrame(CGRect::new(
            CGPoint::new(card_right - temp_w, 14.0),
            CGSize::new(temp_w, 24.0),
        ));
        let temp_color = match snap.cpu_temp_c {
            Some(t) if t >= 88.0 => NSColor::systemRedColor(),
            Some(t) if t >= 75.0 => NSColor::systemOrangeColor(),
            _ => NSColor::labelColor(),
        };
        self.temp_label.setTextColor(Some(&temp_color));
        if let Some(ref icon) = self.temp_icon {
            icon.setFrameOrigin(CGPoint::new(card_right - temp_w - 17.0, 17.5));
            let icon_tint = match snap.cpu_temp_c {
                Some(t) if t >= 88.0 => NSColor::systemRedColor(),
                Some(t) if t >= 75.0 => NSColor::systemOrangeColor(),
                _ => NSColor::secondaryLabelColor(),
            };
            icon.setContentTintColor(Some(&icon_tint));
        }

        let (r, g, b) = health_rgb(snap.health);

        self.available_label
            .setStringValue(&NSString::from_str(&avail_str));
        self.pressure_label
            .setStringValue(&NSString::from_str(&pressure_str));

        self.health_pill.set_health(snap.health);
        self.health_label
            .setStringValue(&NSString::from_str(snap.health.label()));
        self.health_label.sizeToFit();
        let pill_w = (self.health_label.frame().size.width + 26.0).clamp(68.0, 118.0);
        self.health_pill.setFrame(CGRect::new(
            CGPoint::new(POPOVER_WIDTH - 14.0 - pill_w, 12.0),
            CGSize::new(pill_w, 20.0),
        ));
        self.health_label.setFrame(CGRect::new(
            CGPoint::new(17.5, 3.0),
            CGSize::new(pill_w - 22.0, 14.0),
        ));
        let pill_text_color = match snap.health {
            HealthLevel::Normal => {
                NSColor::colorWithSRGBRed_green_blue_alpha(r * 0.85, g * 0.85, b * 0.85, 1.0)
            }
            HealthLevel::Elevated => {
                NSColor::colorWithSRGBRed_green_blue_alpha(r, g * 0.92, b, 1.0)
            }
            HealthLevel::Critical => NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0),
        };
        self.health_label.setTextColor(Some(&pill_text_color));

        self.stacked_bar.update(snap);
        self.sparkline.update(history, snap.health);

        self.app_val
            .setStringValue(&NSString::from_str(&format_bytes(snap.app_bytes)));
        self.wired_val
            .setStringValue(&NSString::from_str(&format_bytes(snap.wired_bytes)));
        self.compressed_val
            .setStringValue(&NSString::from_str(&format_bytes(snap.compressed_bytes)));
        self.cached_val
            .setStringValue(&NSString::from_str(&format_bytes(snap.cached_bytes)));

        let swap_text = if snap.swap_used_bytes > 0 {
            format_bytes(snap.swap_used_bytes)
        } else {
            "0 MB".to_string()
        };
        self.swap_val
            .setStringValue(&NSString::from_str(&swap_text));
        if snap.swap_total_bytes > 0 {
            let tip = format!(
                "{} used of {} allocated swap",
                format_bytes(snap.swap_used_bytes),
                format_bytes(snap.swap_total_bytes)
            );
            self.swap_val.setToolTip(Some(&NSString::from_str(&tip)));
        } else {
            self.swap_val.setToolTip(None);
        }
        self.free_val
            .setStringValue(&NSString::from_str(&format_bytes(snap.free_bytes)));

        let max_app_bytes = top_apps.first().map_or(1, |a| a.bytes.max(1)) as f64;
        for (idx, row) in self.app_rows.iter().enumerate() {
            if let Some(entry) = top_apps.get(idx) {
                row.name_label
                    .setStringValue(&NSString::from_str(&entry.name));
                let count_str = if entry.process_count > 1 {
                    format!("×{}", entry.process_count)
                } else {
                    String::new()
                };
                row.count_label
                    .setStringValue(&NSString::from_str(&count_str));
                row.bar
                    .set_fraction((entry.bytes as f64 / max_app_bytes).clamp(0.0, 1.0));
                row.value_label
                    .setStringValue(&NSString::from_str(&format_bytes(entry.bytes)));
            } else {
                row.name_label.setStringValue(&NSString::from_str(""));
                row.count_label.setStringValue(&NSString::from_str(""));
                row.bar.set_fraction(0.0);
                row.value_label.setStringValue(&NSString::from_str(""));
            }
        }
    }
}

fn make_sf_symbol(name: &str, point_size: f64, weight: f64) -> Option<Retained<NSImage>> {
    let sym = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(point_size, weight);
    let configured = sym.imageWithSymbolConfiguration(&cfg).unwrap_or(sym);
    configured.setTemplate(true);
    Some(configured)
}

fn make_label(
    mtm: MainThreadMarker,
    text: &str,
    frame: CGRect,
    font: &NSFont,
    color: &NSColor,
    alignment: NSTextAlignment,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    field.setFrame(frame);
    field.setFont(Some(font));
    field.setTextColor(Some(color));
    field.setAlignment(alignment);
    field.setDrawsBackground(false);
    field.setBezeled(false);
    field.setEditable(false);
    field.setSelectable(false);
    field
}

fn add_breakdown_row(
    mtm: MainThreadMarker,
    parent: &GlassCardView,
    rect: CGRect,
    dot_kind: DotKind,
    label: &str,
    font_label: &NSFont,
    font_val: &NSFont,
) -> Retained<NSTextField> {
    let dot = CategoryDotView::new(
        mtm,
        CGRect::new(
            CGPoint::new(rect.origin.x, rect.origin.y + 5.0),
            CGSize::new(5.5, 5.5),
        ),
        dot_kind,
    );
    parent.addSubview(&dot);

    let name = make_label(
        mtm,
        label,
        CGRect::new(
            CGPoint::new(rect.origin.x + 10.0, rect.origin.y),
            CGSize::new(66.0, rect.size.height),
        ),
        font_label,
        &NSColor::secondaryLabelColor(),
        NSTextAlignment::Left,
    );
    parent.addSubview(&name);

    let val = make_label(
        mtm,
        "--",
        CGRect::new(
            CGPoint::new(rect.origin.x + rect.size.width - 50.0, rect.origin.y),
            CGSize::new(50.0, rect.size.height),
        ),
        font_val,
        &NSColor::labelColor(),
        NSTextAlignment::Right,
    );
    parent.addSubview(&val);
    val
}

fn make_footer_button(
    mtm: MainThreadMarker,
    frame: CGRect,
    title: &str,
    symbol: &str,
    destructive: bool,
    target: &AnyObject,
    action: Sel,
) -> Retained<HoverPillButton> {
    let btn = HoverPillButton::new(mtm, frame, destructive);

    // SAFETY: `NSFontWeightMedium`, `NSFontAttributeName`, and `NSForegroundColorAttributeName`
    // are AppKit static constants.
    let (w_med, font_key, color_key) = unsafe {
        (
            NSFontWeightMedium,
            NSFontAttributeName,
            NSForegroundColorAttributeName,
        )
    };
    let font = NSFont::systemFontOfSize_weight(11.0, w_med);
    let tint = NSColor::secondaryLabelColor();
    let attrs = NSDictionary::from_slices(
        &[font_key, color_key],
        &[font.as_ref() as &AnyObject, tint.as_ref() as &AnyObject],
    );
    let ns_title = NSString::from_str(title);
    // SAFETY: `attrs` maps AppKit attribute keys to valid `NSFont`/`NSColor` instances.
    let attr_title = unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &ns_title,
            Some(&attrs),
        )
    };
    btn.setAttributedTitle(&attr_title);
    btn.setContentTintColor(Some(&tint));

    if let Some(icon) = make_sf_symbol(symbol, 11.0, w_med) {
        btn.setImage(Some(&icon));
        btn.setImagePosition(NSCellImagePosition::ImageLeft);
    }

    // SAFETY: `target` stays alive for the application lifetime and implements `action`.
    unsafe {
        btn.setTarget(Some(target));
        btn.setAction(Some(action));
    }
    btn
}
