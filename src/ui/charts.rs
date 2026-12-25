use crate::metrics::{HealthLevel, MemoryHistory, MemorySnapshot, HISTORY_LEN};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, AnyThread, DeclaredClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBezierPath, NSButton, NSColor, NSEvent, NSGradient, NSTrackingArea, NSTrackingAreaOptions,
    NSView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::cell::Cell;

// ---------------------------------------------------------------------------
// FlippedView: top-left coordinate origin container for clean AppKit layouts
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

// ---------------------------------------------------------------------------
// GlassCardView: macOS Control-Center style frosted surface card with hairline border
// ---------------------------------------------------------------------------

pub struct GlassCardIvars {
    show_vertical_divider: Cell<bool>,
    horizontal_divider_y: Cell<f64>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = GlassCardIvars]
    pub struct GlassCardView;

    impl GlassCardView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let inset_rect = CGRect::new(
                CGPoint::new(bounds.origin.x + 0.5, bounds.origin.y + 0.5),
                CGSize::new(
                    (bounds.size.width - 1.0).max(1.0),
                    (bounds.size.height - 1.0).max(1.0),
                ),
            );
            let card = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                inset_rect, 11.0, 11.0,
            );

            // Subtle adaptive translucent surface that works cleanly in both Light & Dark Mode.
            NSColor::controlBackgroundColor()
                .colorWithAlphaComponent(0.32)
                .setFill();
            card.fill();

            // Crisp 0.5pt hairline edge stroke.
            NSColor::labelColor()
                .colorWithAlphaComponent(0.085)
                .setStroke();
            card.setLineWidth(0.75);
            card.stroke();

            if self.ivars().show_vertical_divider.get() {
                let mid_x = (bounds.size.width * 0.5).floor() + 0.5;
                NSColor::labelColor()
                    .colorWithAlphaComponent(0.07)
                    .setStroke();
                let line = NSBezierPath::bezierPath();
                line.setLineWidth(0.75);
                line.moveToPoint(CGPoint::new(mid_x, 10.0));
                line.lineToPoint(CGPoint::new(mid_x, bounds.size.height - 10.0));
                line.stroke();
            }

            let h_div = self.ivars().horizontal_divider_y.get();
            if h_div > 0.0 {
                let y = h_div.floor() + 0.5;
                NSColor::labelColor()
                    .colorWithAlphaComponent(0.07)
                    .setStroke();
                let line = NSBezierPath::bezierPath();
                line.setLineWidth(0.75);
                line.moveToPoint(CGPoint::new(12.0, y));
                line.lineToPoint(CGPoint::new(bounds.size.width - 12.0, y));
                line.stroke();
            }
        }
    }
);

impl GlassCardView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(GlassCardIvars {
            show_vertical_divider: Cell::new(false),
            horizontal_divider_y: Cell::new(0.0),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn set_vertical_divider(&self, enabled: bool) {
        self.ivars().show_vertical_divider.set(enabled);
        self.setNeedsDisplay(true);
    }

    pub fn set_horizontal_divider_y(&self, y: f64) {
        self.ivars().horizontal_divider_y.set(y);
        self.setNeedsDisplay(true);
    }
}

// ---------------------------------------------------------------------------
// HealthPillView: refined tinted status capsule with hairline border & glow dot
// ---------------------------------------------------------------------------

pub struct HealthPillIvars {
    health: Cell<HealthLevel>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = HealthPillIvars]
    pub struct HealthPillView;

    impl HealthPillView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let inset = CGRect::new(
                CGPoint::new(0.5, 0.5),
                CGSize::new(
                    (bounds.size.width - 1.0).max(1.0),
                    (bounds.size.height - 1.0).max(1.0),
                ),
            );
            let health = self.ivars().health.get();
            let (r, g, b) = health_rgb(health);

            let radius = inset.size.height * 0.5;
            let pill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                inset, radius, radius,
            );

            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.13).setFill();
            pill.fill();

            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.25).setStroke();
            pill.setLineWidth(0.75);
            pill.stroke();

            // Glowing core dot on left
            let dot_size = 5.5;
            let dot_y = (bounds.size.height - dot_size) * 0.5;
            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.28).setFill();
            NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                CGPoint::new(6.5, dot_y - 1.0),
                CGSize::new(dot_size + 2.0, dot_size + 2.0),
            ))
            .fill();

            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).setFill();
            NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                CGPoint::new(7.5, dot_y),
                CGSize::new(dot_size, dot_size),
            ))
            .fill();
        }
    }
);

impl HealthPillView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(HealthPillIvars {
            health: Cell::new(HealthLevel::Normal),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn set_health(&self, health: HealthLevel) {
        self.ivars().health.set(health);
        self.setNeedsDisplay(true);
    }
}

// ---------------------------------------------------------------------------
// StackedMemoryBarView: jewel-like segmented bar with crisp optical gaps
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct BarFractions {
    app: f64,
    wired: f64,
    compressed: f64,
    cached: f64,
}

pub struct StackedBarIvars {
    fractions: Cell<BarFractions>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = StackedBarIvars]
    pub struct StackedMemoryBarView;

    impl StackedMemoryBarView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let radius = bounds.size.height * 0.5;
            let clip_path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                bounds, radius, radius,
            );

            NSColor::labelColor()
                .colorWithAlphaComponent(0.075)
                .setFill();
            clip_path.fill();
            clip_path.addClip();

            let f = self.ivars().fractions.get();
            let total_w = bounds.size.width;
            let h = bounds.size.height;
            let gap = 1.5;

            let segments = [
                (f.app, NSColor::systemBlueColor()),
                (f.wired, NSColor::systemPurpleColor()),
                (f.compressed, NSColor::systemOrangeColor()),
                (
                    f.cached,
                    NSColor::systemTealColor().colorWithAlphaComponent(0.75),
                ),
            ];

            let mut x = 0.0;
            for (frac, color) in segments {
                let raw_w = frac.clamp(0.0, 1.0) * total_w;
                if raw_w < 1.5 {
                    continue;
                }
                let seg_w = (raw_w - gap).max(1.5).min((total_w - x).max(0.0));
                if seg_w < 1.0 {
                    break;
                }
                color.setFill();
                let seg_rect = CGRect::new(CGPoint::new(x, 0.0), CGSize::new(seg_w, h));
                let seg_r = (h * 0.35).min(seg_w * 0.5);
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(seg_rect, seg_r, seg_r)
                    .fill();
                x += seg_w + gap;
            }
        }
    }
);

impl StackedMemoryBarView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(StackedBarIvars {
            fractions: Cell::new(BarFractions::default()),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn update(&self, snap: &MemorySnapshot) {
        let total = snap.total_bytes.max(1) as f64;
        self.ivars().fractions.set(BarFractions {
            app: (snap.app_bytes as f64 / total).clamp(0.0, 1.0),
            wired: (snap.wired_bytes as f64 / total).clamp(0.0, 1.0),
            compressed: (snap.compressed_bytes as f64 / total).clamp(0.0, 1.0),
            cached: (snap.cached_bytes as f64 / total).clamp(0.0, 1.0),
        });
        self.setNeedsDisplay(true);
    }
}

// ---------------------------------------------------------------------------
// SparklineView: smooth cubic-Bezier curve with vertical gradient & live dot
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct SparklineData {
    samples: [f64; HISTORY_LEN],
    len: usize,
    health: HealthLevel,
}

impl Default for SparklineData {
    fn default() -> Self {
        Self {
            samples: [0.0; HISTORY_LEN],
            len: 0,
            health: HealthLevel::Normal,
        }
    }
}

pub struct SparklineIvars {
    data: Cell<SparklineData>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SparklineIvars]
    pub struct SparklineView;

    impl SparklineView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let card = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, 7.0, 7.0);
            NSColor::labelColor()
                .colorWithAlphaComponent(0.035)
                .setFill();
            card.fill();
            card.addClip();

            // Subtle 50% and 80% reference guide lines
            NSColor::labelColor()
                .colorWithAlphaComponent(0.06)
                .setStroke();
            for level in [0.50_f64, 0.80_f64] {
                let y = (bounds.size.height * level).floor() + 0.5;
                let guide = NSBezierPath::bezierPath();
                guide.setLineWidth(0.75);
                guide.moveToPoint(CGPoint::new(0.0, y));
                guide.lineToPoint(CGPoint::new(bounds.size.width, y));
                guide.stroke();
            }

            let data = self.ivars().data.get();
            if data.len == 0 {
                return;
            }

            let (r, g, b) = health_rgb(data.health);
            let pad_y = 6.0;
            let right_pad = 5.0;
            let usable_w = (bounds.size.width - right_pad).max(1.0);
            let usable_h = (bounds.size.height - pad_y * 2.0).max(1.0);
            let step_x = usable_w / (HISTORY_LEN.saturating_sub(1) as f64);
            let offset_slots = HISTORY_LEN.saturating_sub(data.len);

            let mut pts = [CGPoint::new(0.0, 0.0); HISTORY_LEN];
            for (i, slot) in pts.iter_mut().take(data.len).enumerate() {
                let pct = data.samples[i].clamp(0.0, 100.0) / 100.0;
                let x = (offset_slots + i) as f64 * step_x;
                let y = pad_y + pct * usable_h;
                *slot = CGPoint::new(x, y);
            }

            let line = NSBezierPath::bezierPath();
            let fill = NSBezierPath::bezierPath();

            if data.len == 1 {
                let p = pts[0];
                let left = CGPoint::new((p.x - 14.0).max(0.0), p.y);
                line.moveToPoint(left);
                line.lineToPoint(p);
                fill.moveToPoint(CGPoint::new(left.x, 0.0));
                fill.lineToPoint(left);
                fill.lineToPoint(p);
                fill.lineToPoint(CGPoint::new(p.x, 0.0));
            } else {
                let first = pts[0];
                line.moveToPoint(first);
                fill.moveToPoint(CGPoint::new(first.x, 0.0));
                fill.lineToPoint(first);

                // Smooth horizontal-tangent cubic Bezier interpolation (monotone, no overshoot).
                for i in 1..data.len {
                    let prev = pts[i - 1];
                    let curr = pts[i];
                    let mid_x = (prev.x + curr.x) * 0.5;
                    let c1 = CGPoint::new(mid_x, prev.y);
                    let c2 = CGPoint::new(mid_x, curr.y);
                    line.curveToPoint_controlPoint1_controlPoint2(curr, c1, c2);
                    fill.curveToPoint_controlPoint1_controlPoint2(curr, c1, c2);
                }

                let last = pts[data.len - 1];
                fill.lineToPoint(CGPoint::new(last.x, 0.0));
            }
            fill.closePath();

            // Vertical fade gradient under the sparkline (270 deg = top to bottom in AppKit).
            let top_col = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.24);
            let bot_col = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.0);
            if let Some(grad) =
                NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &top_col, &bot_col)
            {
                grad.drawInBezierPath_angle(&fill, 270.0);
            }

            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.92).setStroke();
            line.setLineWidth(1.65);
            line.stroke();

            // Glowing live endpoint dot at the newest sample.
            let last = pts[data.len - 1];
            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.28).setFill();
            NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                CGPoint::new(last.x - 4.0, last.y - 4.0),
                CGSize::new(8.0, 8.0),
            ))
            .fill();
            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).setFill();
            NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                CGPoint::new(last.x - 2.25, last.y - 2.25),
                CGSize::new(4.5, 4.5),
            ))
            .fill();
        }
    }
);

impl SparklineView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(SparklineIvars {
            data: Cell::new(SparklineData::default()),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn update(&self, history: &MemoryHistory, health: HealthLevel) {
        let mut samples = [0.0; HISTORY_LEN];
        let len = history.copy_ordered(&mut samples);
        self.ivars().data.set(SparklineData {
            samples,
            len,
            health,
        });
        self.setNeedsDisplay(true);
    }
}

// ---------------------------------------------------------------------------
// MiniAppBarView: slim proportional capsule bar for top processes
// ---------------------------------------------------------------------------

pub struct MiniBarIvars {
    fraction: Cell<f64>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = MiniBarIvars]
    pub struct MiniAppBarView;

    impl MiniAppBarView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let frac = self.ivars().fraction.get().clamp(0.0, 1.0);
            if frac <= 0.005 {
                return;
            }
            let r = bounds.size.height * 0.5;
            NSColor::labelColor()
                .colorWithAlphaComponent(0.065)
                .setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, r, r).fill();

            let fill_w = (bounds.size.width * frac)
                .max(bounds.size.height)
                .min(bounds.size.width);
            let fill_rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(fill_w, bounds.size.height));
            NSColor::systemBlueColor()
                .colorWithAlphaComponent(0.62)
                .setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(fill_rect, r, r).fill();
        }
    }
);

impl MiniAppBarView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(MiniBarIvars {
            fraction: Cell::new(0.0),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn set_fraction(&self, frac: f64) {
        self.ivars().fraction.set(frac.clamp(0.0, 1.0));
        self.setNeedsDisplay(true);
    }
}

// ---------------------------------------------------------------------------
// CategoryDotView: tiny colored indicator dot for Breakdown Card rows
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum DotKind {
    App,
    Wired,
    Compressed,
    Cached,
    Swap,
    Available,
}

pub struct CategoryDotIvars {
    kind: Cell<DotKind>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = CategoryDotIvars]
    pub struct CategoryDotView;

    impl CategoryDotView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let color = match self.ivars().kind.get() {
                DotKind::App => NSColor::systemBlueColor(),
                DotKind::Wired => NSColor::systemPurpleColor(),
                DotKind::Compressed => NSColor::systemOrangeColor(),
                DotKind::Cached => NSColor::systemTealColor().colorWithAlphaComponent(0.80),
                DotKind::Swap => NSColor::tertiaryLabelColor(),
                DotKind::Available => NSColor::systemGreenColor(),
            };
            color.setFill();
            NSBezierPath::bezierPathWithOvalInRect(self.bounds()).fill();
        }
    }
);

impl CategoryDotView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect, kind: DotKind) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(CategoryDotIvars {
            kind: Cell::new(kind),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

// ---------------------------------------------------------------------------
// HoverPillButton: borderless macOS Control-Center style action button with hover highlight
// ---------------------------------------------------------------------------

pub struct HoverPillIvars {
    hovered: Cell<bool>,
    destructive: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = HoverPillIvars]
    pub struct HoverPillButton;

    impl HoverPillButton {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty_rect: CGRect) {
            if self.ivars().hovered.get() {
                let bounds = self.bounds();
                let pill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, 6.0, 6.0);
                if self.ivars().destructive.get() {
                    NSColor::systemRedColor()
                        .colorWithAlphaComponent(0.14)
                        .setFill();
                } else {
                    NSColor::labelColor()
                        .colorWithAlphaComponent(0.08)
                        .setFill();
                }
                pill.fill();
            }
            // SAFETY: Calling `super`'s `drawRect:` renders the button's icon & title cleanly.
            unsafe {
                let _: () = msg_send![super(self), drawRect: dirty_rect];
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().hovered.set(true);
            NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hovered.set(false);
            NSView::setNeedsDisplay(self, true);
        }
    }
);

impl HoverPillButton {
    pub fn new(mtm: MainThreadMarker, frame: CGRect, destructive: bool) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(HoverPillIvars {
            hovered: Cell::new(false),
            destructive: Cell::new(destructive),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSButton`.
        let btn: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        btn.setBordered(false);

        let opts = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: `btn` is a valid `NSResponder`/`NSView` owner for this tracking area,
        // and `InVisibleRect` automatically keeps the rect synchronized with bounds.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0)),
                opts,
                Some(&btn),
                None,
            )
        };
        btn.addTrackingArea(&area);
        btn
    }
}

// ---------------------------------------------------------------------------
// BrimLogoView: minimal geometric squircle logo mark for the popover header
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct BrimLogoView;

    impl BrimLogoView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let w = bounds.size.width;
            let h = bounds.size.height;
            let r = w * 0.24;

            let inset = CGRect::new(
                CGPoint::new(0.5, 0.5),
                CGSize::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
            );
            let squircle = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inset, r, r);

            // Sleek deep-slate gradient surface
            let top = NSColor::colorWithSRGBRed_green_blue_alpha(0.16, 0.18, 0.25, 1.0);
            let bot = NSColor::colorWithSRGBRed_green_blue_alpha(0.08, 0.09, 0.13, 1.0);
            if let Some(grad) =
                NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &top, &bot)
            {
                grad.drawInBezierPath_angle(&squircle, 270.0);
            }

            // Crisp luminous inner edge
            NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.16).setStroke();
            squircle.setLineWidth(0.75);
            squircle.stroke();

            // Three stacked memory-headroom bars inside (bottom-up in non-flipped NSView)
            let pad_x = w * 0.22;
            let bar_w = w - pad_x * 2.0;
            let bar_h = (h * 0.125).max(1.8);
            let bar_r = bar_h * 0.5;

            // Bottom bar (vibrant blue)
            let b1 = CGRect::new(CGPoint::new(pad_x, h * 0.22), CGSize::new(bar_w, bar_h));
            NSColor::colorWithSRGBRed_green_blue_alpha(0.32, 0.66, 1.0, 1.0).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b1, bar_r, bar_r).fill();

            // Middle bar (cyan-teal, slightly shorter)
            let b2 = CGRect::new(
                CGPoint::new(pad_x, h * 0.435),
                CGSize::new(bar_w * 0.78, bar_h),
            );
            NSColor::colorWithSRGBRed_green_blue_alpha(0.35, 0.88, 0.80, 0.95).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b2, bar_r, bar_r).fill();

            // Top headroom bar (subtle translucent track + glowing live green dot)
            let b3 = CGRect::new(
                CGPoint::new(pad_x, h * 0.65),
                CGSize::new(bar_w * 0.56, bar_h),
            );
            NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.28).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b3, bar_r, bar_r).fill();

            let dot_d = (h * 0.16).max(2.6);
            let dot_rect = CGRect::new(
                CGPoint::new(w - pad_x - dot_d, h * 0.65 - (dot_d - bar_h) * 0.5),
                CGSize::new(dot_d, dot_d),
            );
            NSColor::colorWithSRGBRed_green_blue_alpha(0.19, 0.84, 0.36, 1.0).setFill();
            NSBezierPath::bezierPathWithOvalInRect(dot_rect).fill();
        }
    }
);

impl BrimLogoView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

pub const fn health_rgb(health: HealthLevel) -> (f64, f64, f64) {
    match health {
        HealthLevel::Normal => (0.19, 0.82, 0.35),
        HealthLevel::Elevated => (1.0, 0.62, 0.04),
        HealthLevel::Critical => (1.0, 0.27, 0.23),
    }
}
