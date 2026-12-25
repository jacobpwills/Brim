use crate::metrics::{format_bytes, format_total_gb, MemoryHistory, MemorySnapshot};
use crate::thermal::format_temp;
use crate::ui::charts::{
    BrimLogoView, CategoryDotView, DotKind, FlippedView, GlassCardView, HoverPillButton,
    SparklineView, StackedMemoryBarView, StatusDotView,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{sel, AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSCellImagePosition, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSImage,
    NSImageSymbolConfiguration, NSTextAlignment, NSTextField, NSViewController,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

pub const POPOVER_WIDTH: f64 = 276.0;
pub const POPOVER_HEIGHT: f64 = 266.0;

pub struct PopoverContent {
    pub controller: Retained<NSViewController>,
    pub display_button: Retained<HoverPillButton>,
    login_button: Retained<HoverPillButton>,
    status_dot: Retained<StatusDotView>,
    status_label: Retained<NSTextField>,
    used_big_label: Retained<NSTextField>,
    total_label: Retained<NSTextField>,
    temp_label: Retained<NSTextField>,
    subtitle_label: Retained<NSTextField>,
    stacked_bar: Retained<StackedMemoryBarView>,
    sparkline: Retained<SparklineView>,
    app_val: Retained<NSTextField>,
    wired_val: Retained<NSTextField>,
    compressed_val: Retained<NSTextField>,
    cached_val: Retained<NSTextField>,
    swap_val: Retained<NSTextField>,
    free_val: Retained<NSTextField>,
}

impl PopoverContent {
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        let pad = 14.0;
        let card_w = POPOVER_WIDTH - pad * 2.0; // 248pt
        let card_pad = 12.0;
        let card_inner_w = card_w - card_pad * 2.0; // 224pt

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
        let (w_reg, w_med, w_semi) = unsafe {
            (
                NSFontWeightRegular,
                NSFontWeightMedium,
                NSFontWeightSemibold,
            )
        };

        let font_title = NSFont::systemFontOfSize_weight(12.5, w_semi);
        let font_status = NSFont::systemFontOfSize_weight(11.0, w_med);
        let font_hero = NSFont::monospacedDigitSystemFontOfSize_weight(22.5, w_semi);
        let font_total = NSFont::monospacedDigitSystemFontOfSize_weight(12.0, w_reg);
        let font_temp = NSFont::monospacedDigitSystemFontOfSize_weight(19.0, w_semi);
        let font_sub = NSFont::monospacedDigitSystemFontOfSize_weight(11.0, w_reg);
        let font_label = NSFont::systemFontOfSize_weight(11.0, w_reg);
        let font_val = NSFont::monospacedDigitSystemFontOfSize_weight(11.0, w_med);

        // ── 1. Minimal Top Strip ─────────────────────────────────────────────
        let logo = BrimLogoView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 13.0), CGSize::new(18.0, 18.0)),
        );
        root.addSubview(&logo);

        let header_title = make_label(
            mtm,
            "Brim",
            CGRect::new(CGPoint::new(pad + 24.0, 13.5), CGSize::new(80.0, 17.0)),
            &font_title,
            &NSColor::labelColor(),
            NSTextAlignment::Left,
        );
        root.addSubview(&header_title);

        let status_dot = StatusDotView::new(
            mtm,
            CGRect::new(CGPoint::new(POPOVER_WIDTH - pad - 52.0, 19.0), CGSize::new(5.5, 5.5)),
        );
        root.addSubview(&status_dot);

        let status_label = make_label(
            mtm,
            "Normal",
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - 44.0, 14.5),
                CGSize::new(44.0, 15.0),
            ),
            &font_status,
            &NSColor::secondaryLabelColor(),
            NSTextAlignment::Right,
        );
        root.addSubview(&status_label);

        // ── 2. Unified Minimal Hero Card ─────────────────────────────────────
        let hero_card = GlassCardView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 40.0), CGSize::new(card_w, 110.0)),
        );
        root.addSubview(&hero_card);

        let used_big_label = make_label(
            mtm,
            "-- GB",
            CGRect::new(CGPoint::new(card_pad, 10.0), CGSize::new(100.0, 27.0)),
            &font_hero,
            &NSColor::labelColor(),
            NSTextAlignment::Left,
        );
        hero_card.addSubview(&used_big_label);

        let total_label = make_label(
            mtm,
            "/ -- GB",
            CGRect::new(CGPoint::new(card_pad + 86.0, 19.0), CGSize::new(60.0, 15.0)),
            &font_total,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Left,
        );
        hero_card.addSubview(&total_label);

        let temp_label = make_label(
            mtm,
            "--°C",
            CGRect::new(
                CGPoint::new(card_w - card_pad - 58.0, 12.5),
                CGSize::new(58.0, 23.0),
            ),
            &font_temp,
            &NSColor::labelColor(),
            NSTextAlignment::Right,
        );
        hero_card.addSubview(&temp_label);

        let subtitle_label = make_label(
            mtm,
            "--% · -- free",
            CGRect::new(CGPoint::new(card_pad, 39.0), CGSize::new(165.0, 14.0)),
            &font_sub,
            &NSColor::secondaryLabelColor(),
            NSTextAlignment::Left,
        );
        hero_card.addSubview(&subtitle_label);

        let cpu_caption = make_label(
            mtm,
            "CPU",
            CGRect::new(
                CGPoint::new(card_w - card_pad - 48.0, 39.0),
                CGSize::new(48.0, 14.0),
            ),
            &font_sub,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Right,
        );
        hero_card.addSubview(&cpu_caption);

        let stacked_bar = StackedMemoryBarView::new(
            mtm,
            CGRect::new(
                CGPoint::new(card_pad, 60.0),
                CGSize::new(card_inner_w, 6.0),
            ),
        );
        hero_card.addSubview(&stacked_bar);

        let sparkline = SparklineView::new(
            mtm,
            CGRect::new(
                CGPoint::new(card_pad, 73.0),
                CGSize::new(card_inner_w, 27.0),
            ),
        );
        hero_card.addSubview(&sparkline);

        // ── 3. Clean Typographic Breakdown (no extra card box) ───────────────
        let col_w = 114.0;
        let col1_x = pad + 2.0;
        let col2_x = POPOVER_WIDTH - pad - col_w - 2.0;

        let app_val = add_breakdown_row(
            mtm,
            &root,
            CGRect::new(CGPoint::new(col1_x, 162.0), CGSize::new(col_w, 15.0)),
            DotKind::App,
            "App",
            &font_label,
            &font_val,
        );
        let wired_val = add_breakdown_row(
            mtm,
            &root,
            CGRect::new(CGPoint::new(col2_x, 162.0), CGSize::new(col_w, 15.0)),
            DotKind::Wired,
            "Wired",
            &font_label,
            &font_val,
        );
        let compressed_val = add_breakdown_row(
            mtm,
            &root,
            CGRect::new(CGPoint::new(col1_x, 183.0), CGSize::new(col_w, 15.0)),
            DotKind::Compressed,
            "Comp.",
            &font_label,
            &font_val,
        );
        let cached_val = add_breakdown_row(
            mtm,
            &root,
            CGRect::new(CGPoint::new(col2_x, 183.0), CGSize::new(col_w, 15.0)),
            DotKind::Cached,
            "Cached",
            &font_label,
            &font_val,
        );
        let swap_val = add_breakdown_row(
            mtm,
            &root,
            CGRect::new(CGPoint::new(col1_x, 204.0), CGSize::new(col_w, 15.0)),
            DotKind::Swap,
            "Swap",
            &font_label,
            &font_val,
        );
        let free_val = add_breakdown_row(
            mtm,
            &root,
            CGRect::new(CGPoint::new(col2_x, 204.0), CGSize::new(col_w, 15.0)),
            DotKind::Available,
            "Free",
            &font_label,
            &font_val,
        );

        // ── 4. Minimal Footer ────────────────────────────────────────────────
        let footer_y = 231.0;
        let footer_h = 25.0;

        let display_button = make_footer_button(
            mtm,
            CGRect::new(CGPoint::new(pad, footer_y), CGSize::new(72.0, footer_h)),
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
                CGSize::new(108.0, footer_h),
            ),
            " Launch at Login",
            "circle",
            false,
            target,
            sel!(toggleLogin:),
        );
        login_button.setToolTip(Some(&NSString::from_str("Launch Brim automatically at login")));
        root.addSubview(&login_button);

        let quit_button = make_footer_button(
            mtm,
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - 54.0, footer_y),
                CGSize::new(54.0, footer_h),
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
            status_dot,
            status_label,
            used_big_label,
            total_label,
            temp_label,
            subtitle_label,
            stacked_bar,
            sparkline,
            app_val,
            wired_val,
            compressed_val,
            cached_val,
            swap_val,
            free_val,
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

    pub fn update(&self, snap: &MemorySnapshot, history: &MemoryHistory, temp_fahrenheit: bool) {
        let used_str = format_bytes(snap.used_bytes);
        let total_str = format!("/ {}", format_total_gb(snap.total_bytes));
        let pct = snap.used_percent.round() as u32;
        let sub_str = format!("{pct}% · {} free", format_bytes(snap.free_bytes));

        self.used_big_label
            .setStringValue(&NSString::from_str(&used_str));
        self.used_big_label.sizeToFit();
        let used_w = self.used_big_label.frame().size.width.max(40.0);
        self.used_big_label.setFrame(CGRect::new(
            CGPoint::new(12.0, 10.0),
            CGSize::new(used_w, 27.0),
        ));

        self.total_label
            .setStringValue(&NSString::from_str(&total_str));
        self.total_label
            .setFrameOrigin(CGPoint::new(12.0 + used_w + 4.0, 19.0));

        let temp_str = snap.cpu_temp_c.map_or_else(
            || "--°".to_string(),
            |t| format_temp(t, temp_fahrenheit),
        );
        self.temp_label
            .setStringValue(&NSString::from_str(&temp_str));
        let temp_color = match snap.cpu_temp_c {
            Some(t) if t >= 88.0 => NSColor::systemRedColor(),
            Some(t) if t >= 75.0 => NSColor::systemOrangeColor(),
            _ => NSColor::labelColor(),
        };
        self.temp_label.setTextColor(Some(&temp_color));
        self.subtitle_label
            .setStringValue(&NSString::from_str(&sub_str));

        self.status_dot.set_health(snap.health);
        self.status_label
            .setStringValue(&NSString::from_str(snap.health.label()));
        self.status_label.sizeToFit();
        let lbl_w = self.status_label.frame().size.width.max(32.0);
        self.status_label.setFrame(CGRect::new(
            CGPoint::new(POPOVER_WIDTH - 14.0 - lbl_w, 14.5),
            CGSize::new(lbl_w, 15.0),
        ));
        self.status_dot.setFrameOrigin(CGPoint::new(
            POPOVER_WIDTH - 14.0 - lbl_w - 10.0,
            19.0,
        ));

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
    parent: &FlippedView,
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
            CGSize::new(5.0, 5.0),
        ),
        dot_kind,
    );
    parent.addSubview(&dot);

    let name = make_label(
        mtm,
        label,
        CGRect::new(
            CGPoint::new(rect.origin.x + 9.0, rect.origin.y),
            CGSize::new(56.0, rect.size.height),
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
            CGPoint::new(rect.origin.x + rect.size.width - 52.0, rect.origin.y),
            CGSize::new(52.0, rect.size.height),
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

    // SAFETY: AppKit static constants.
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
