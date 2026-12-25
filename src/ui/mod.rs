pub mod charts;
pub mod popover;
pub mod status_bar;

use crate::config::{
    is_launch_at_login_enabled, set_launch_at_login, AppConfig, RefreshInterval, StatusFormat,
};
use crate::metrics::{format_status_text, sample_memory, MemoryHistory, MemorySnapshot};
use crate::processes::{AppMemoryEntry, ProcessScanner};
use crate::thermal::{format_temp, ThermalReader};
use crate::ui::popover::{PopoverContent, POPOVER_HEIGHT, POPOVER_WIDTH, TOP_APPS_ROWS};
use crate::ui::status_bar::StatusBarAssets;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{define_class, sel, DeclaredClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
    NSEventMask, NSEventType, NSMenu, NSMenuItem, NSPopover, NSPopoverBehavior, NSPopoverDelegate,
    NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSView,
};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{NSNotification, NSRectEdge, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer};
use std::cell::{OnceCell, RefCell};
use std::process::Command;
use std::ptr::NonNull;

struct RuntimeState {
    config: AppConfig,
    snapshot: MemorySnapshot,
    history: MemoryHistory,
    scanner: ProcessScanner,
    thermal: ThermalReader,
    top_apps: Vec<AppMemoryEntry>,
    last_bar_render: Option<(String, crate::metrics::HealthLevel, bool)>,
    timer: Option<Retained<NSTimer>>,
    global_monitor: Option<Retained<AnyObject>>,
}

pub struct AppDelegateIvars {
    state: RefCell<RuntimeState>,
    status_item: OnceCell<Retained<NSStatusItem>>,
    assets: OnceCell<StatusBarAssets>,
    popover: OnceCell<Retained<NSPopover>>,
    popover_content: OnceCell<PopoverContent>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = AppDelegateIvars]
    pub struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            self.setup_ui();
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            self.remove_global_monitor();
            if let Some(timer) = self.ivars().state.borrow_mut().timer.take() {
                timer.invalidate();
            }
        }
    }

    unsafe impl NSPopoverDelegate for AppDelegate {
        #[unsafe(method(popoverDidClose:))]
        fn popover_did_close(&self, _notification: &NSNotification) {
            self.remove_global_monitor();
        }
    }

    impl AppDelegate {
        #[unsafe(method(tick:))]
        fn tick(&self, _timer: Option<&NSTimer>) {
            self.refresh_sample(false);
        }

        #[unsafe(method(statusItemClicked:))]
        fn status_item_clicked(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let app = NSApplication::sharedApplication(mtm);
            let is_right_click = app
                .currentEvent()
                .is_some_and(|ev| ev.r#type() == NSEventType::RightMouseUp);

            if is_right_click {
                self.close_popover();
                if let Some(button) = self
                    .ivars()
                    .status_item
                    .get()
                    .and_then(|item| item.button(mtm))
                {
                    let origin = CGPoint::new(0.0, button.bounds().size.height + 4.0);
                    self.show_options_menu(mtm, &button, origin, true);
                }
            } else {
                self.toggle_popover();
            }
        }

        #[unsafe(method(openDisplayMenu:))]
        fn open_display_menu(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let Some(content) = self.ivars().popover_content.get() else {
                return;
            };
            let btn = &content.display_button;
            let origin = CGPoint::new(0.0, btn.bounds().size.height + 4.0);
            self.show_options_menu(mtm, btn, origin, false);
        }

        #[unsafe(method(openActivityMonitor:))]
        fn open_activity_monitor(&self, _sender: Option<&AnyObject>) {
            self.close_popover();
            let _ = Command::new("open")
                .args(["-a", "Activity Monitor"])
                .spawn();
        }

        #[unsafe(method(selectFormatFromMenu:))]
        fn select_format_from_menu(&self, sender: Option<&NSMenuItem>) {
            let Some(item) = sender else { return };
            let fmt = StatusFormat::from_index(item.tag());
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.format = fmt;
                st.config.save();
            }
            self.redraw_status_bar();
        }

        #[unsafe(method(selectRefreshFromMenu:))]
        fn select_refresh_from_menu(&self, sender: Option<&NSMenuItem>) {
            let Some(item) = sender else { return };
            let interval = RefreshInterval::from_index(item.tag());
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.refresh = interval;
                st.config.save();
            }
            self.restart_timer(interval);
        }

        #[unsafe(method(toggleDot:))]
        fn toggle_dot(&self, _sender: Option<&AnyObject>) {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.show_dot = !st.config.show_dot;
                st.config.save();
            }
            self.redraw_status_bar();
        }

        #[unsafe(method(toggleCpuTemp:))]
        fn toggle_cpu_temp(&self, _sender: Option<&AnyObject>) {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.show_cpu_temp = !st.config.show_cpu_temp;
                st.config.save();
            }
            self.redraw_status_bar();
        }

        #[unsafe(method(toggleTempUnit:))]
        fn toggle_temp_unit(&self, _sender: Option<&AnyObject>) {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.temp_fahrenheit = !st.config.temp_fahrenheit;
                st.config.save();
            }
            self.redraw_status_bar();
            if self.is_popover_shown() {
                self.redraw_popover();
            }
        }

        #[unsafe(method(toggleLogin:))]
        fn toggle_login(&self, _sender: Option<&AnyObject>) {
            let next = !is_launch_at_login_enabled();
            let _ = set_launch_at_login(next);
            if let Some(content) = self.ivars().popover_content.get() {
                content.sync_login_button(is_launch_at_login_enabled());
            }
        }

        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let app = NSApplication::sharedApplication(mtm);
            app.terminate(None);
        }
    }
);

impl AppDelegate {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let config = AppConfig::load();
        let this = mtm.alloc::<Self>().set_ivars(AppDelegateIvars {
            state: RefCell::new(RuntimeState {
                config,
                snapshot: MemorySnapshot::default(),
                history: MemoryHistory::new(),
                scanner: ProcessScanner::new(),
                thermal: ThermalReader::new(),
                top_apps: Vec::new(),
                last_bar_render: None,
                timer: None,
                global_monitor: None,
            }),
            status_item: OnceCell::new(),
            assets: OnceCell::new(),
            popover: OnceCell::new(),
            popover_content: OnceCell::new(),
        });
        // SAFETY: `NSObject::init` is the designated initializer of `NSObject`.
        unsafe { objc2::msg_send![super(this), init] }
    }

    fn setup_ui(&self) {
        let mtm = MainThreadMarker::from(self);

        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = status_item.button(mtm) {
            // SAFETY: `self` is retained as the NSApplication delegate for the app lifetime,
            // and `statusItemClicked:` is defined on `AppDelegate`.
            unsafe {
                button.setTarget(Some(self));
                button.setAction(Some(sel!(statusItemClicked:)));
            }
            button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        }

        let assets = StatusBarAssets::new();
        let config = self.ivars().state.borrow().config;

        let _ = self.ivars().status_item.set(status_item);
        let _ = self.ivars().assets.set(assets);

        // Defer popover & process scanning until the user actually clicks the menu bar item
        // so background startup stays ultra-lean.
        self.refresh_sample(false);
        self.restart_timer(config.refresh);
    }

    fn ensure_popover_initialized(&self, mtm: MainThreadMarker) {
        if self.ivars().popover.get().is_some() {
            return;
        }
        let content = PopoverContent::new(mtm, self);
        let popover = NSPopover::new(mtm);
        popover.setContentSize(CGSize::new(POPOVER_WIDTH, POPOVER_HEIGHT));
        popover.setBehavior(NSPopoverBehavior::Transient);
        popover.setAnimates(true);
        popover.setContentViewController(Some(&content.controller));
        popover.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(self)));

        let _ = self.ivars().popover.set(popover);
        let _ = self.ivars().popover_content.set(content);
    }

    fn restart_timer(&self, interval: RefreshInterval) {
        if let Some(old) = self.ivars().state.borrow_mut().timer.take() {
            old.invalidate();
        }
        // SAFETY: `self` lives for the entire app run loop and implements `tick:`.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                interval.seconds(),
                self,
                sel!(tick:),
                None,
                true,
            )
        };
        // Allow macOS Timer Coalescing so wake-ups align with system idle windows (saves battery).
        timer.setTolerance(interval.seconds() * 0.25);
        let run_loop = NSRunLoop::mainRunLoop();
        // SAFETY: `NSRunLoopCommonModes` is a Foundation static constant.
        unsafe {
            run_loop.addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        self.ivars().state.borrow_mut().timer = Some(timer);
    }

    fn is_popover_shown(&self) -> bool {
        self.ivars().popover.get().is_some_and(|p| p.isShown())
    }

    fn refresh_sample(&self, force_process_scan: bool) {
        let scan_processes = force_process_scan || self.is_popover_shown();

        {
            let mut st = self.ivars().state.borrow_mut();
            let temp_c = st.thermal.read_cpu_temp_c();
            let snap = sample_memory(temp_c);
            st.snapshot = snap;
            st.history.push(snap.used_percent);
            if scan_processes {
                st.top_apps = st.scanner.top_apps(TOP_APPS_ROWS);
            }
        }

        self.redraw_status_bar();

        if self.is_popover_shown() {
            self.redraw_popover();
        }
    }

    fn redraw_status_bar(&self) {
        let mtm = MainThreadMarker::from(self);
        let (Some(item), Some(assets)) = (self.ivars().status_item.get(), self.ivars().assets.get())
        else {
            return;
        };
        let Some(button) = item.button(mtm) else {
            return;
        };
        let mut st = self.ivars().state.borrow_mut();
        let ram_text = format_status_text(&st.snapshot, st.config.format);
        let text = if st.config.show_cpu_temp {
            if let Some(temp_c) = st.snapshot.cpu_temp_c {
                format!(
                    "{} · {ram_text}",
                    format_temp(temp_c, st.config.temp_fahrenheit)
                )
            } else {
                ram_text
            }
        } else {
            ram_text
        };
        let health = st.snapshot.health;
        let show_dot = st.config.show_dot;

        // Skip AppKit/WindowServer compositing when the menu bar readout is unchanged.
        if let Some((ref prev_text, prev_health, prev_dot)) = st.last_bar_render
            && prev_text == &text
            && prev_health == health
            && prev_dot == show_dot
        {
            return;
        }
        assets.apply(&button, &text, health, show_dot);
        st.last_bar_render = Some((text, health, show_dot));
    }

    fn redraw_popover(&self) {
        let Some(content) = self.ivars().popover_content.get() else {
            return;
        };
        let st = self.ivars().state.borrow();
        content.update(
            &st.snapshot,
            &st.history,
            &st.top_apps,
            st.config.temp_fahrenheit,
        );
    }

    fn toggle_popover(&self) {
        if self.is_popover_shown() {
            self.close_popover();
            return;
        }

        let mtm = MainThreadMarker::from(self);
        self.ensure_popover_initialized(mtm);
        let (Some(popover), Some(item)) =
            (self.ivars().popover.get(), self.ivars().status_item.get())
        else {
            return;
        };
        let Some(button) = item.button(mtm) else {
            return;
        };

        {
            let mut st = self.ivars().state.borrow_mut();
            let temp_c = st.thermal.read_cpu_temp_c();
            st.snapshot = sample_memory(temp_c);
            st.top_apps = st.scanner.top_apps(TOP_APPS_ROWS);
        }
        self.redraw_status_bar();
        self.redraw_popover();
        if let Some(content) = self.ivars().popover_content.get() {
            content.sync_login_button(is_launch_at_login_enabled());
        }

        popover.showRelativeToRect_ofView_preferredEdge(button.bounds(), &button, NSRectEdge::MinY);
        self.install_global_monitor();
    }

    fn close_popover(&self) {
        if let Some(popover) = self.ivars().popover.get()
            && popover.isShown()
        {
            // SAFETY: `performClose:` with `None` sender is safe on the main thread when shown.
            unsafe {
                popover.performClose(None);
            }
        }
        self.remove_global_monitor();
    }

    fn install_global_monitor(&self) {
        self.remove_global_monitor();
        let Some(popover) = self.ivars().popover.get().cloned() else {
            return;
        };
        let mask = NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown;
        let handler = RcBlock::new(move |_event: NonNull<NSEvent>| {
            if popover.isShown() {
                // SAFETY: Global event monitors run on the main thread; closing our shown popover is valid.
                unsafe {
                    popover.performClose(None);
                }
            }
        });
        let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &handler);
        self.ivars().state.borrow_mut().global_monitor = monitor;
    }

    fn remove_global_monitor(&self) {
        if let Some(monitor) = self.ivars().state.borrow_mut().global_monitor.take() {
            // SAFETY: `monitor` is the exact token returned by `addGlobalMonitorForEventsMatchingMask_handler`.
            unsafe {
                NSEvent::removeMonitor(&monitor);
            }
        }
    }

    fn show_options_menu(
        &self,
        mtm: MainThreadMarker,
        anchor: &NSView,
        origin: CGPoint,
        include_quit: bool,
    ) {
        let cfg = self.ivars().state.borrow().config;
        let menu = NSMenu::new(mtm);

        let style_hdr = make_section_header(mtm, "Status Bar Format");
        menu.addItem(&style_hdr);
        for fmt in StatusFormat::ALL {
            let mi = make_menu_item(
                mtm,
                fmt.menu_label(),
                sel!(selectFormatFromMenu:),
                self,
                fmt.index(),
                cfg.format == fmt,
            );
            menu.addItem(&mi);
        }

        menu.addItem(&NSMenuItem::separatorItem(mtm));

        let temp_item = make_menu_item(
            mtm,
            "Show CPU Temperature",
            sel!(toggleCpuTemp:),
            self,
            0,
            cfg.show_cpu_temp,
        );
        menu.addItem(&temp_item);

        let unit_item = make_menu_item(
            mtm,
            "Use Fahrenheit (°F)",
            sel!(toggleTempUnit:),
            self,
            0,
            cfg.temp_fahrenheit,
        );
        menu.addItem(&unit_item);

        let dot_item = make_menu_item(
            mtm,
            "Show Status Dot",
            sel!(toggleDot:),
            self,
            0,
            cfg.show_dot,
        );
        menu.addItem(&dot_item);

        let login_item = make_menu_item(
            mtm,
            "Launch at Login",
            sel!(toggleLogin:),
            self,
            0,
            is_launch_at_login_enabled(),
        );
        menu.addItem(&login_item);

        menu.addItem(&NSMenuItem::separatorItem(mtm));

        let rate_hdr = make_section_header(mtm, "Refresh Rate");
        menu.addItem(&rate_hdr);
        for interval in RefreshInterval::ALL {
            let title = format!("Every {}", interval.short_label());
            let mi = make_menu_item(
                mtm,
                &title,
                sel!(selectRefreshFromMenu:),
                self,
                interval.index(),
                cfg.refresh == interval,
            );
            menu.addItem(&mi);
        }

        if include_quit {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            let am_item = make_menu_item(
                mtm,
                "Open Activity Monitor",
                sel!(openActivityMonitor:),
                self,
                0,
                false,
            );
            menu.addItem(&am_item);

            let quit_item = make_menu_item(mtm, "Quit Brim", sel!(quitApp:), self, 0, false);
            menu.addItem(&quit_item);
        }

        menu.popUpMenuPositioningItem_atLocation_inView(None, origin, Some(anchor));
    }
}

fn make_section_header(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
    let ns_title = NSString::from_str(title);
    let empty_key = NSString::from_str("");
    // SAFETY: `NSMenuItem` init with nil action creates a clean disabled section label.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &ns_title, None, &empty_key)
    };
    item.setEnabled(false);
    item
}

fn make_menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: objc2::runtime::Sel,
    target: &AppDelegate,
    tag: isize,
    checked: bool,
) -> Retained<NSMenuItem> {
    let ns_title = NSString::from_str(title);
    let empty_key = NSString::from_str("");
    // SAFETY: `target` stays alive for the application's lifetime and implements `action`.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &ns_title,
            Some(action),
            &empty_key,
        )
    };
    // SAFETY: `target` is valid and retained as the app delegate.
    unsafe {
        item.setTarget(Some(target));
    }
    item.setTag(tag);
    item.setState(if checked {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    item
}
