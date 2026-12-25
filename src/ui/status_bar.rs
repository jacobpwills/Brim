use crate::metrics::HealthLevel;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::AnyThread;
use objc2_app_kit::{
    NSBezierPath, NSCellImagePosition, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSImage, NSStatusBarButton,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

/// Cached Retina-crisp status dots and tabular-digit font so per-tick status bar updates
/// allocate zero images and never jitter horizontally as digits change.
pub struct StatusBarAssets {
    dot_normal: Retained<NSImage>,
    dot_elevated: Retained<NSImage>,
    dot_critical: Retained<NSImage>,
    title_attrs: Retained<NSDictionary<NSString, AnyObject>>,
}

impl StatusBarAssets {
    pub fn new() -> Self {
        let dot_normal = make_status_dot(0.19, 0.82, 0.35);
        let dot_elevated = make_status_dot(1.0, 0.62, 0.04);
        let dot_critical = make_status_dot(1.0, 0.27, 0.23);

        // SAFETY: `NSFontWeightMedium` is a constant static provided by AppKit.
        let weight = unsafe { NSFontWeightMedium };
        // Matches macOS native menu bar typography (clock / battery percentage).
        let font = NSFont::monospacedDigitSystemFontOfSize_weight(12.0, weight);
        // SAFETY: `NSFontAttributeName` is a constant static AppKit attribute key.
        let font_key: &NSString = unsafe { NSFontAttributeName };
        let font_obj: &AnyObject = font.as_ref();
        let title_attrs = NSDictionary::from_slices(&[font_key], &[font_obj]);

        Self {
            dot_normal,
            dot_elevated,
            dot_critical,
            title_attrs,
        }
    }

    pub fn apply(
        &self,
        button: &NSStatusBarButton,
        text: &str,
        health: HealthLevel,
        show_dot: bool,
    ) {
        if show_dot {
            let dot = match health {
                HealthLevel::Normal => &self.dot_normal,
                HealthLevel::Elevated => &self.dot_elevated,
                HealthLevel::Critical => &self.dot_critical,
            };
            button.setImage(Some(dot));
            button.setImagePosition(NSCellImagePosition::ImageLeft);
        } else {
            button.setImage(None);
            button.setImagePosition(NSCellImagePosition::NoImage);
        }

        // AppKit naturally inserts compact spacing between `ImageLeft` and the title;
        // a thin hair space keeps the rhythm crisp without excessive whitespace.
        let title_str = if show_dot {
            format!("\u{2009}{text}")
        } else {
            text.to_string()
        };
        let ns_text = NSString::from_str(&title_str);

        // SAFETY: `title_attrs` maps `NSFontAttributeName` to a valid `NSFont` instance,
        // satisfying AppKit's attribute dictionary contract for `NSAttributedString`.
        let attr_title = unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &ns_text,
                Some(&self.title_attrs),
            )
        };
        button.setAttributedTitle(&attr_title);
    }
}

fn make_status_dot(r: f64, g: f64, b: f64) -> Retained<NSImage> {
    let size = CGSize::new(9.0, 12.0);
    let block = RcBlock::new(move |_rect: CGRect| -> Bool {
        // Soft halo ring for depth on both Light and Dark macOS menu bars.
        NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.24).setFill();
        NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
            CGPoint::new(0.5, 2.0),
            CGSize::new(8.0, 8.0),
        ))
        .fill();

        // Crisp 6pt core dot optically centered with menu bar text cap height.
        NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).setFill();
        NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
            CGPoint::new(1.5, 3.0),
            CGSize::new(6.0, 6.0),
        ))
        .fill();

        Bool::YES
    });

    let image = NSImage::imageWithSize_flipped_drawingHandler(size, false, &block);
    image.setTemplate(false);
    image
}
