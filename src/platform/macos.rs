use super::Signals;
use block2::RcBlock;
use cat_cursor::volume::{Change, Output, Volume};
use glam::{DVec2, dvec2};
use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSCursor, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSPasteboard,
    NSPasteboardTypeString, NSView, NSWindow, NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayHideCursor, CGDisplayShowCursor, CGError, CGEvent, CGEventSource,
    CGEventSourceStateID, CGEventType, CGGetDisplaysWithPoint, CGMainDisplayID, CGMouseButton,
    CGRectMakeWithDictionaryRepresentation, CGWindowID, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGMainMenuWindowLevel, kCGNullWindowID, kCGPopUpMenuWindowLevel, kCGWindowAlpha, kCGWindowBounds,
    kCGWindowIsOnscreen, kCGWindowLayer, kCGWindowOwnerName, kCGWindowOwnerPID,
};
use objc2_foundation::{NSPoint, NSString};
use std::{
    env,
    ffi::c_void,
    fs, io,
    path::PathBuf,
    process::Command,
    ptr::{self, NonNull},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicI32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use winit::{
    event_loop::EventLoopBuilder,
    platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
};

/// Above menus and the Dock, below nothing but the system's own cursor.
const LEVEL: isize = 2001;

/// Whether the system shows our own point as its cursor.
pub const POINT_IS_CURSOR: bool = false;

/// The system gives the arrow back by itself when a process ends, however it
/// ends, so nothing needs to stand guard here.
pub fn run_guard() -> bool {
    false
}

/// What it prints goes to whatever started it.
pub fn attach_console() {}

pub fn open_folder(folder: PathBuf) {
    // `open` is done in a moment, but not in the middle of a frame.
    thread::spawn(move || Command::new("open").arg(folder).status());
}

pub fn open_url(url: &str) {
    let url = url.to_string();
    thread::spawn(move || Command::new("open").arg(url).status());
}

const AUTOSTART_LABEL: &str = "local.pawcursor";

fn autostart_plist_path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("HOME")?).join("Library/LaunchAgents").join(format!("{AUTOSTART_LABEL}.plist")))
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn render_launch_agent_plist(exe: &str) -> String {
    let escaped = xml_escape(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{AUTOSTART_LABEL}</string>
  <key>AssociatedBundleIdentifiers</key>
  <array>
    <string>{AUTOSTART_LABEL}</string>
  </array>
  <key>ProgramArguments</key>
  <array>
    <string>{escaped}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

pub fn autostart_enabled() -> bool {
    autostart_plist_path().is_some_and(|path| path.is_file())
}

pub fn set_autostart(enabled: bool) -> io::Result<()> {
    let path = autostart_plist_path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME not set"))?;
    if !enabled {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        };
    }
    let exe = env::current_exe()?;
    let exe_str = exe.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 executable path"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, render_launch_agent_plist(exe_str))
}

/// Keeps the LaunchAgent path up to date if the user moved the app (e.g. into `/Applications`).
pub fn sync_autostart() {
    let Some(path) = autostart_plist_path().filter(|p| p.is_file()) else { return };
    let Ok(exe) = env::current_exe() else { return };
    let Some(exe_str) = exe.to_str() else { return };
    // Never overwrite a valid LaunchAgent with a temporary DMG mount path.
    if exe_str.starts_with("/Volumes/") {
        return;
    }
    let desired = render_launch_agent_plist(exe_str);
    if fs::read_to_string(&path).ok().as_deref() != Some(desired.as_str()) {
        let _ = fs::write(path, desired);
    }
}

/// Puts `text` on the clipboard.
pub fn copy(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: the type is a constant of the system.
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// The event loop goes on while a menu is open.
pub fn before_menu() {}

pub fn prepare(builder: &mut EventLoopBuilder<()>) {
    builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
}

pub fn attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes.with_has_shadow(false)
}

fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: winit's handle is its live content view, and winit only hands it
    // out on the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    view.window()
}

fn set_overlay_level(window: &Window, level: isize, bring_front: bool) {
    if let Some(window) = ns_window(window) {
        if window.level() != level {
            window.setLevel(level);
            window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle
                    | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
        }
        if bring_front {
            // Accessory apps are never active, so plain `set_visible(true)` (`orderFront:`)
            // can leave a previously hidden overlay behind other apps or occluded.
            window.orderFrontRegardless();
        }
    }
}

pub fn keep_on_top(window: &Window) {
    set_overlay_level(window, LEVEL, false);
}

/// Keeps the corner cat bed above all normal windows/Dock while staying strictly beneath the cat.
pub fn keep_below_cat(window: &Window) {
    set_overlay_level(window, LEVEL - 1, false);
}

/// Brings an overlay window cleanly back on screen after being hidden.
pub fn show_overlay(window: &Window, below_cat: bool) {
    set_overlay_level(window, if below_cat { LEVEL - 1 } else { LEVEL }, true);
}

pub fn pointer() -> Option<DVec2> {
    let event = CGEvent::new(None)?;
    let at = CGEvent::location(Some(&event));
    Some(dvec2(at.x, at.y))
}

fn is_popup_menu_layer(layer: i32) -> bool {
    // AppKit NSMenu popups, context menus, submenus, and menu bar dropdowns live at
    // `kCGPopUpMenuWindowLevel` (101), with nested overlays/submenus occasionally up to +4.
    (kCGPopUpMenuWindowLevel..=kCGPopUpMenuWindowLevel + 4).contains(&layer)
}

fn is_popup_menu_bounds(x: f64, y: f64, width: f64, height: f64, at: DVec2) -> bool {
    if width < 24.0 || height < 16.0 || (width >= 900.0 && height >= 600.0) {
        return false;
    }
    at.x >= x && at.x <= x + width && at.y >= y && at.y <= y + height
}

fn cg_to_cocoa(at: DVec2, primary_height: f64) -> NSPoint {
    NSPoint::new(at.x, primary_height - at.y)
}

fn is_popup_menu_dict(dict: &CFDictionary, at: DVec2) -> bool {
    let layer = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowLayer).cast());
        (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
    };
    let Some(layer) = layer else { return false };
    if !is_popup_menu_layer(layer) {
        return false;
    }

    let onscreen = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowIsOnscreen).cast());
        ptr.is_null() || (&*ptr.cast::<CFBoolean>()).as_bool()
    };
    if !onscreen {
        return false;
    }

    let alpha = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowAlpha).cast());
        if ptr.is_null() { 1.0 } else { (&*ptr.cast::<CFNumber>()).as_f64().unwrap_or(1.0) }
    };
    if alpha <= 0.01 {
        return false;
    }

    let bounds = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowBounds).cast());
        if ptr.is_null() {
            None
        } else {
            let mut rect = CGRect::default();
            let bounds_dict: &CFDictionary = &*ptr.cast();
            CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut rect).then_some(rect)
        }
    };
    bounds.is_some_and(|rect| is_popup_menu_bounds(rect.origin.x, rect.origin.y, rect.size.width, rect.size.height, at))
}

/// Whether `at` (in global desktop points) currently hovers the interactive area
/// of an on-screen popup menu (right-click context menu, submenu, or tray dropdown).
///
/// Uses WindowServer's real click hit-testing (`NSWindow::windowNumberAtPoint`) so
/// transparent drop-shadow padding around menus does not trigger false positives.
pub fn over_menu(at: DVec2) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let primary_height = CGDisplayBounds(CGMainDisplayID()).size.height;
    if primary_height <= 0.0 {
        return false;
    }
    let hit = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(cg_to_cocoa(at, primary_height), 0, mtm);
    if hit <= 0 {
        return false;
    }
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, hit as CGWindowID) else {
        return false;
    };
    if list.count() == 0 {
        return false;
    }
    // SAFETY: `CGWindowListCopyWindowInfo` returns a CFArray of CFDictionary entries.
    let dict_ptr = unsafe { list.value_at_index(0) };
    if dict_ptr.is_null() {
        return false;
    }
    // SAFETY: Element 0 is a valid CFDictionary for the lifetime of `list`.
    let dict: &CFDictionary = unsafe { &*dict_ptr.cast() };
    is_popup_menu_dict(dict, at)
}

fn is_fullscreen_candidate_layer(layer: i32) -> bool {
    // Normal app windows / macOS fullscreen spaces / borderless games live at layer 0;
    // exclusive/shielding fullscreen overlays sit above the menu bar (24) and below our cat (2001).
    // Explicitly excludes desktop/wallpaper (< 0), Dock (20), and Menubar (24) regardless of OS locale.
    layer == 0 || (layer > kCGMainMenuWindowLevel && layer < LEVEL as i32)
}

fn covers_display(rect: CGRect, display: CGRect) -> bool {
    const EPS: f64 = 2.0;
    rect.size.width >= display.size.width - EPS
        && rect.size.height >= display.size.height - EPS
        && rect.origin.x <= display.origin.x + EPS
        && rect.origin.y <= display.origin.y + EPS
        && rect.origin.x + rect.size.width >= display.origin.x + display.size.width - EPS
        && rect.origin.y + rect.size.height >= display.origin.y + display.size.height - EPS
}

/// On notched MacBooks, native fullscreen spaces sit below the camera housing (~32..44pt)
/// while hiding the menu bar.
fn covers_below_notch(rect: CGRect, display: CGRect) -> bool {
    const EPS: f64 = 2.0;
    const MAX_NOTCH: f64 = 46.0;
    rect.origin.x <= display.origin.x + EPS
        && rect.origin.x + rect.size.width >= display.origin.x + display.size.width - EPS
        && rect.origin.y >= display.origin.y - EPS
        && rect.origin.y <= display.origin.y + MAX_NOTCH
        && rect.origin.y + rect.size.height >= display.origin.y + display.size.height - EPS
}

fn is_menubar_on_display(rect: CGRect, display: CGRect) -> bool {
    rect.size.width >= display.size.width * 0.5
        && rect.size.height > 0.0
        && rect.size.height <= 64.0
        && rect.origin.x < display.origin.x + display.size.width
        && rect.origin.x + rect.size.width > display.origin.x
        && rect.origin.y >= display.origin.y - 2.0
        && rect.origin.y <= display.origin.y + 4.0
}

fn display_at(at: DVec2) -> CGDirectDisplayID {
    let mut display: CGDirectDisplayID = 0;
    let mut count: u32 = 0;
    let err = unsafe { CGGetDisplaysWithPoint(CGPoint { x: at.x, y: at.y }, 1, &mut display, &mut count) };
    if err == CGError::Success && count > 0 { display } else { CGMainDisplayID() }
}

/// PIDs of normal foreground-capable user apps (excludes Dock, Window Server, Wallpaper,
/// Control Center, Spotlight, etc. independently of system language).
fn regular_app_pids(own_pid: i32) -> Vec<i32> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .map(|app| app.processIdentifier())
        .filter(|&pid| pid != own_pid)
        .collect()
}

/// Whether the display under `at` is currently occupied by a fullscreen movie, game,
/// or native macOS fullscreen space.
pub fn is_fullscreen(at: DVec2) -> bool {
    let display = display_at(at);
    let display_bounds = CGDisplayBounds(display);
    if display_bounds.size.width <= 0.0 || display_bounds.size.height <= 0.0 {
        return false;
    }
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID) else {
        return false;
    };
    let own_pid = std::process::id() as i32;
    // Reading activationPolicy can synchronously query LaunchServices for
    // every running app. Share one list within this probe only, if needed.
    let mut regular_pids = None;
    let mut has_menubar = false;
    let mut has_below_notch_cover = false;

    for i in 0..list.count() {
        // SAFETY: `CGWindowListCopyWindowInfo` returns a CFArray of CFDictionary entries.
        let dict_ptr = unsafe { list.value_at_index(i) };
        if dict_ptr.is_null() {
            continue;
        }
        // SAFETY: Each element is a valid CFDictionary for the lifetime of `list`.
        let dict: &CFDictionary = unsafe { &*dict_ptr.cast() };

        let onscreen = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowIsOnscreen).cast());
            ptr.is_null() || (&*ptr.cast::<CFBoolean>()).as_bool()
        };
        if !onscreen {
            continue;
        }

        let alpha = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowAlpha).cast());
            if ptr.is_null() { 1.0 } else { (&*ptr.cast::<CFNumber>()).as_f64().unwrap_or(1.0) }
        };
        if alpha <= 0.01 {
            continue;
        }

        let layer = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowLayer).cast());
            (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
        };
        let Some(layer) = layer else { continue };

        let bounds = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowBounds).cast());
            if ptr.is_null() {
                None
            } else {
                let mut rect = CGRect::default();
                let bounds_dict: &CFDictionary = &*ptr.cast();
                CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut rect).then_some(rect)
            }
        };
        let Some(rect) = bounds else { continue };

        if layer == kCGMainMenuWindowLevel && is_menubar_on_display(rect, display_bounds) {
            has_menubar = true;
            continue;
        }

        if !is_fullscreen_candidate_layer(layer) {
            continue;
        }

        let full = covers_display(rect, display_bounds);
        if !full && !covers_below_notch(rect, display_bounds) {
            continue;
        }
        let pid = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowOwnerPID).cast());
            (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
        };
        let Some(pid) = pid else { continue };
        if !regular_pids.get_or_insert_with(|| regular_app_pids(own_pid)).contains(&pid) {
            continue;
        }
        if full {
            return true;
        }
        has_below_notch_cover = true;
    }

    has_below_notch_cover && !has_menubar
}

#[repr(C)]
struct AudioProperty {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        property: *const AudioProperty,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

/// A property of an audio device that is four bytes long.
fn audio(object: u32, selector: &[u8; 4], scope: &[u8; 4], element: u32) -> Option<[u8; 4]> {
    let property =
        AudioProperty { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*scope), element };
    let (mut size, mut data) = (4, [0; 4]);
    // SAFETY: it writes at most `size` bytes, and every pointer is live.
    let status =
        unsafe { AudioObjectGetPropertyData(object, &property, 0, ptr::null(), &mut size, data.as_mut_ptr().cast()) };
    (status == 0 && size == 4).then_some(data)
}

fn volume() -> Option<(u32, Output)> {
    let id = u32::from_ne_bytes(audio(1, b"dOut", b"glob", 0)?);
    if id == 0 {
        return None;
    }
    let scalar = |selector, channel| {
        audio(id, selector, b"outp", channel).map(f32::from_ne_bytes).filter(|n| (0.0..=1.0).contains(n))
    };
    let level = scalar(b"vmvc", 0).or_else(|| scalar(b"volm", 0)).or_else(|| {
        let l = scalar(b"volm", 1)?;
        Some((l + scalar(b"volm", 2).unwrap_or(l)) * 0.5)
    });
    let muted = audio(id, b"mute", b"outp", 0).map(|value| u32::from_ne_bytes(value) != 0);
    Some((id, Output { level, muted }))
}

// NX_SUBTYPE_AUX_CONTROL_BUTTONS. data1 packs the media key and its transition.
// This monitor only observes system-defined media events, never typed text.
fn media_key(data: isize) -> Option<Change> {
    if (data >> 8) & 255 != 0x0a {
        return None;
    }
    match data >> 16 {
        0 => Some(Change::Up),
        1 => Some(Change::Down),
        7 if data & 1 == 0 => Some(Change::ToggleMute),
        _ => None,
    }
}

/// Whether an app is bouncing in the Dock.
fn launching() -> bool {
    // Some never say that they are done.
    const AT_MOST: f64 = 15.0;
    NSWorkspace::sharedWorkspace().runningApplications().iter().any(|app| {
        !app.isFinishedLaunching()
            && app.activationPolicy() == NSApplicationActivationPolicy::Regular
            && app.launchDate().is_some_and(|date| -date.timeIntervalSinceNow() < AT_MOST)
    })
}

pub struct Senses {
    /// Passive global scroll monitor (never blocks or delays events in Chrome/other apps).
    scroll_monitor: Option<Retained<AnyObject>>,
    /// Signed scroll delta accumulated in fixed-point hundredths of a pixel.
    scroll_delta: Arc<AtomicI32>,
    scrolls: u32,
    clicks: [Button; 2],
    volume: Option<(u32, Output)>,
    key: Arc<AtomicI32>,
    control_click: Option<bool>,
    volume_checked: Instant,
    loading: bool,
    loading_checked: Instant,
}

impl Senses {
    pub fn new() -> Self {
        let now = Instant::now();
        let scroll_delta = Arc::new(AtomicI32::new(0));
        let key = Arc::new(AtomicI32::new(-1));
        let scroll_monitor = MainThreadMarker::new().and_then(|_| {
            let accum = Arc::clone(&scroll_delta);
            let pending = Arc::clone(&key);
            let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
                // SAFETY: AppKit passes a valid NSEvent pointer to the monitor handler.
                let event = unsafe { event.as_ref() };
                if event.r#type() == NSEventType::SystemDefined {
                    if event.subtype().0 == 8 && media_key(event.data1()).is_some() {
                        pending.store(event.data1() as i32, Ordering::Relaxed);
                    }
                    return;
                }
                let dy = event.scrollingDeltaY();
                let dx = event.scrollingDeltaX();
                // Negate macOS scrollingDeltaY so scrolling down a page is positive
                // (matching browser WheelEvent.deltaY for both trackpad and mouse wheel).
                let raw = if dy.abs() >= 1e-4 { -dy } else { -dx };
                let scale = if event.hasPreciseScrollingDeltas() { 1.0 } else { 18.0 };
                let px = raw * scale;
                if px.abs() >= 0.4 {
                    let fixed = (px * 100.0).round().clamp(-500_000.0, 500_000.0) as i32;
                    accum.fetch_add(fixed, Ordering::Relaxed);
                }
            });
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel | NSEventMask::SystemDefined,
                &handler,
            )
        });
        Senses {
            scroll_monitor,
            scroll_delta,
            scrolls: scrolls(),
            clicks: clicks().map(Button::new),
            volume: volume(),
            key,
            control_click: None,
            volume_checked: now,
            loading: false,
            loading_checked: now,
        }
    }

    pub fn read(&mut self) -> Signals {
        let now = Instant::now();
        let held = |button| CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, button);
        let mut signals = Signals {
            buttons: [CGMouseButton::Left, CGMouseButton::Right, CGMouseButton::Center].map(held),
            ..Default::default()
        };
        for (i, count) in clicks().into_iter().enumerate() {
            signals.buttons[i] = self.clicks[i].sample(count, signals.buttons[i]);
        }
        if !signals.buttons[0] {
            self.control_click = None;
        } else if *self
            .control_click
            .get_or_insert_with(|| NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Control))
        {
            signals.buttons[0] = false;
            signals.buttons[1] = true;
        }
        let delta = self.scroll_delta.swap(0, Ordering::Relaxed);
        if delta != 0 {
            signals.scroll = delta as f32 / 100.0;
        } else if self.scroll_monitor.is_none() {
            let scrolls = scrolls();
            if scrolls != self.scrolls {
                signals.scroll = 40.0;
            }
            self.scrolls = scrolls;
        }
        let key = media_key(self.key.swap(-1, Ordering::Relaxed) as isize);
        if key.is_some() || now - self.volume_checked > Duration::from_millis(70) {
            self.volume_checked = now;
            let next = volume();
            if let (Some((old_id, old)), Some((new_id, new))) = (self.volume, next)
                && old_id == new_id
            {
                signals.volume = new.changed_from(old);
            }
            self.volume = next;
            if signals.volume.is_none()
                && let Some(change) = key
            {
                // Only fall back to the key when the associated control is unavailable.
                let output = next.map(|(_, o)| o).unwrap_or_default();
                if (change == Change::ToggleMute && output.muted.is_none())
                    || (change != Change::ToggleMute && output.level.is_none())
                {
                    signals.volume = Some(Volume::key(change));
                }
            }
        }
        if now - self.loading_checked > Duration::from_millis(500) {
            self.loading_checked = now;
            self.loading = launching();
        }
        signals.loading = self.loading;
        signals
    }
}

impl Drop for Senses {
    fn drop(&mut self) {
        if let Some(monitor) = self.scroll_monitor.take() {
            // SAFETY: `monitor` is the exact token returned by `addGlobalMonitorForEventsMatchingMask_handler`.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }
}

/// A down counter and a physical state can change in different polls. Only
/// the counter starts a press. Physical state sustains it through a drag.
struct Button {
    count: u32,
    down: bool,
}

impl Button {
    fn new(count: u32) -> Self {
        Self { count, down: false }
    }

    fn sample(&mut self, count: u32, held: bool) -> bool {
        if count != self.count {
            // A second press may arrive before we sample the release. Give
            // the cat one frame of release, then consume the new press.
            if self.down {
                self.down = false;
                return false;
            }
            self.count = count;
            self.down = true;
        } else {
            self.down &= held;
        }
        self.down
    }
}

fn clicks() -> [u32; 2] {
    [CGEventType::LeftMouseDown, CGEventType::RightMouseDown]
        .map(|kind| CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, kind))
}

fn scrolls() -> u32 {
    CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, CGEventType::ScrollWheel)
}

/// Desktop units a cat unit takes on the display `at` is on.
pub fn scale_at(_at: DVec2) -> f64 {
    1.0
}

/// Pixels a desktop unit takes in `window`.
pub fn pixels(window: &Window) -> f64 {
    window.scale_factor()
}

type Connection = unsafe extern "C" fn() -> i32;
type SetProperty = unsafe extern "C" fn(i32, i32, *const CFString, *const CFType) -> CGError;
type IsVisible = unsafe extern "C" fn() -> u32;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
}

fn symbol(name: &std::ffi::CStr) -> Option<*mut c_void> {
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    // SAFETY: the name is a C string, and any image may be searched.
    let found = unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// Only the app in front may hide the cursor, unless its connection to the
/// window server says otherwise. There is no public way to say so.
fn may_hide() -> bool {
    static MAY: OnceLock<bool> = OnceLock::new();
    *MAY.get_or_init(|| {
        let (Some(connection), Some(set)) = (symbol(c"CGSMainConnectionID"), symbol(c"CGSSetConnectionProperty"))
        else {
            return false;
        };
        let key: CFRetained<CFString> = CFString::from_static_str("SetsCursorInBackground");
        // SAFETY: these are the functions' signatures in every macOS that has
        // them, and both objects live through the call.
        unsafe {
            let connection = std::mem::transmute::<*mut c_void, Connection>(connection)();
            let set = std::mem::transmute::<*mut c_void, SetProperty>(set);
            let yes: &CFType = CFBoolean::new(true);
            set(connection, connection, &*key, yes) == CGError::Success
        }
    })
}

fn visible() -> bool {
    static VISIBLE: OnceLock<Option<IsVisible>> = OnceLock::new();
    let function = VISIBLE.get_or_init(|| {
        // SAFETY: CGCursorIsVisible takes nothing and returns a boolean_t.
        symbol(c"CGCursorIsVisible").map(|f| unsafe { std::mem::transmute::<*mut c_void, IsVisible>(f) })
    });
    // SAFETY: as above.
    function.is_none_or(|f| unsafe { f() } != 0)
}

fn cursor_geom(cursor: &NSCursor) -> (i64, i64, i64, i64) {
    let (spot, size) = (cursor.hotSpot(), cursor.image().size());
    let round = |v: f64| (v * 4.0) as i64;
    (round(spot.x), round(spot.y), round(size.width), round(size.height))
}

fn signature(cursor: &NSCursor) -> (i64, i64, i64, i64, usize) {
    let (sx, sy, sw, sh) = cursor_geom(cursor);
    let bytes = cursor.image().TIFFRepresentation().map_or(0, |d| d.length());
    (sx, sy, sw, sh, bytes)
}

/// How long to keep the system cursor visible after detecting synthetic (non-HID)
/// mouse input from a remote desktop host.
const REMOTE_INPUT_HOLD: Duration = Duration::from_secs(20);
/// How long to hold after an active remote-session overlay window disappears.
const REMOTE_OVERLAY_HOLD: Duration = Duration::from_secs(3);
/// How long to pause cursor hiding after the frozen-cursor circuit breaker trips.
const FREEZE_BREAKER_HOLD: Duration = Duration::from_secs(45);
/// Escalated pause when the circuit breaker trips again shortly after resuming.
const FREEZE_BREAKER_ESCALATED: Duration = Duration::from_secs(120);
/// Window in which a second circuit-breaker trip escalates to the longer hold.
const FREEZE_ESCALATION_WINDOW: Duration = Duration::from_secs(180);
/// How long to back off when the system or remote daemon repeatedly unhides the cursor.
const VISIBILITY_FIGHT_HOLD: Duration = Duration::from_secs(10);
/// Time window for counting repeated visibility bounces.
const VISIBILITY_FIGHT_WINDOW: Duration = Duration::from_secs(2);
/// How long a remote-app frozen-click probe pauses hiding so the mouse can recover.
const CLICK_PROBE_HOLD: Duration = Duration::from_secs(15);
/// Minimum spacing between distinct click bursts so fast double-clicks never trigger the probe.
const CLICK_BURST_GAP: Duration = Duration::from_millis(450);
/// Sustained pure hardware HID motion required to end a synthetic-input pause early.
const LOCAL_HID_RECOVERY: Duration = Duration::from_secs(2);
/// How often to scan `NSWorkspace` / `CGWindowList` for remote desktop hosts and overlays.
const REMOTE_ENV_CHECK: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct EventCounters {
    combined_moves: u32,
    hid_moves: u32,
    combined_clicks: u32,
    hid_clicks: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RemoteEnv {
    host_app_running: bool,
    session_overlay_active: bool,
}

#[derive(Clone, Copy, Debug)]
struct GuardSample {
    now: Instant,
    counters: EventCounters,
    pointer: Option<DVec2>,
    pointer_in_interior: bool,
    cursor_hidden: bool,
    cursor_bounced_visible: bool,
    remote_env: RemoteEnv,
}

fn event_counters() -> EventCounters {
    let count = |state, kind| CGEventSource::counter_for_event_type(state, kind);
    // Read CombinedSessionState BEFORE HIDSystemState so a physical HID event
    // arriving between the two reads increases `hid` relative to `combined`
    // (`combined_delta <= hid_delta`) instead of fabricating positive synthetic excess.
    let combined_moves = count(CGEventSourceStateID::CombinedSessionState, CGEventType::MouseMoved)
        .wrapping_add(count(CGEventSourceStateID::CombinedSessionState, CGEventType::LeftMouseDragged))
        .wrapping_add(count(CGEventSourceStateID::CombinedSessionState, CGEventType::RightMouseDragged));
    let combined_clicks = count(CGEventSourceStateID::CombinedSessionState, CGEventType::LeftMouseDown)
        .wrapping_add(count(CGEventSourceStateID::CombinedSessionState, CGEventType::RightMouseDown));

    let hid_moves = count(CGEventSourceStateID::HIDSystemState, CGEventType::MouseMoved)
        .wrapping_add(count(CGEventSourceStateID::HIDSystemState, CGEventType::LeftMouseDragged))
        .wrapping_add(count(CGEventSourceStateID::HIDSystemState, CGEventType::RightMouseDragged));
    let hid_clicks = count(CGEventSourceStateID::HIDSystemState, CGEventType::LeftMouseDown)
        .wrapping_add(count(CGEventSourceStateID::HIDSystemState, CGEventType::RightMouseDown));

    EventCounters { combined_moves, hid_moves, combined_clicks, hid_clicks }
}

fn pointer_in_display_interior(at: DVec2) -> bool {
    const EDGE_MARGIN: f64 = 4.0;
    let bounds = CGDisplayBounds(display_at(at));
    if bounds.size.width <= EDGE_MARGIN * 2.0 || bounds.size.height <= EDGE_MARGIN * 2.0 {
        return false;
    }
    at.x >= bounds.origin.x + EDGE_MARGIN
        && at.x <= bounds.origin.x + bounds.size.width - EDGE_MARGIN
        && at.y >= bounds.origin.y + EDGE_MARGIN
        && at.y <= bounds.origin.y + bounds.size.height - EDGE_MARGIN
}

fn is_remote_host_name(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "uuremote",
        "gameviewer",
        "uu远程",
        "todesk",
        "sunlogin",
        "向日葵",
        "rustdesk",
        "parsec",
        "anydesk",
        "teamviewer",
        "raylink",
        "splashtop",
        "jumpdesktop",
        "screensharingd",
        "com.apple.screensharing",
        "com.apple.remotemanagement",
        "ardagent",
        "realvnc",
        "vncserver",
        "remoting_me2me",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn is_remote_overlay_layer(layer: i32) -> bool {
    // Exclude normal windows (<= 0), Dock (20), Menubar (24), status-bar tray icons (25),
    // popup menus (101..=105), and our own overlay layer (2001).
    const DOCK_WINDOW_LEVEL: i32 = 20;
    const STATUS_WINDOW_LEVEL: i32 = 25;
    layer > 0
        && layer != DOCK_WINDOW_LEVEL
        && layer != kCGMainMenuWindowLevel
        && layer != STATUS_WINDOW_LEVEL
        && !is_popup_menu_layer(layer)
        && layer < LEVEL as i32
}

fn probe_remote_env() -> RemoteEnv {
    let mut host_pids = Vec::new();
    for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
        let bundle_match = app.bundleIdentifier().is_some_and(|id| is_remote_host_name(&id.to_string()));
        let name_match =
            !bundle_match && app.localizedName().is_some_and(|name| is_remote_host_name(&name.to_string()));
        if bundle_match || name_match {
            host_pids.push(app.processIdentifier());
        }
    }
    let host_app_running = !host_pids.is_empty();
    let mut session_overlay_active = false;

    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    if let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID) {
        for i in 0..list.count() {
            // SAFETY: `CGWindowListCopyWindowInfo` returns a CFArray of CFDictionary entries.
            let dict_ptr = unsafe { list.value_at_index(i) };
            if dict_ptr.is_null() {
                continue;
            }
            // SAFETY: Each element is a valid CFDictionary for the lifetime of `list`.
            let dict: &CFDictionary = unsafe { &*dict_ptr.cast() };

            let layer = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowLayer).cast());
                (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
            };
            let Some(layer) = layer else { continue };
            if !is_remote_overlay_layer(layer) {
                continue;
            }

            let onscreen = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowIsOnscreen).cast());
                ptr.is_null() || (&*ptr.cast::<CFBoolean>()).as_bool()
            };
            if !onscreen {
                continue;
            }

            let alpha = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowAlpha).cast());
                if ptr.is_null() { 1.0 } else { (&*ptr.cast::<CFNumber>()).as_f64().unwrap_or(1.0) }
            };
            if alpha <= 0.01 {
                continue;
            }

            let pid_match = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowOwnerPID).cast());
                (!ptr.is_null())
                    .then(|| &*ptr.cast::<CFNumber>())
                    .and_then(CFNumber::as_i32)
                    .is_some_and(|pid| host_pids.contains(&pid))
            };
            let owner_match = pid_match
                || unsafe {
                    let ptr = dict.value(ptr::from_ref(kCGWindowOwnerName).cast());
                    (!ptr.is_null())
                        .then(|| &*ptr.cast::<CFString>())
                        .is_some_and(|s| is_remote_host_name(&s.to_string()))
                };
            if !owner_match {
                continue;
            }

            let big_enough = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowBounds).cast());
                if ptr.is_null() {
                    false
                } else {
                    let mut rect = CGRect::default();
                    let bounds_dict: &CFDictionary = &*ptr.cast();
                    CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut rect)
                        && rect.size.width >= 16.0
                        && rect.size.height >= 16.0
                }
            };
            if big_enough {
                session_overlay_active = true;
                break;
            }
        }
    }

    RemoteEnv { host_app_running, session_overlay_active }
}

/// Guards `CGDisplayHideCursor` against breaking remote-desktop cursor tracking
/// (e.g., UU Remote switching into relative/game mouse mode when the host cursor
/// becomes hidden) and trips a circuit breaker if cursor motion freezes while hidden.
#[derive(Default)]
struct CursorGuard {
    last_counters: Option<EventCounters>,
    last_pointer: Option<DVec2>,
    /// Running signed excess of combined over HID events; cancels 1-event read-order skew.
    move_excess: i32,
    click_excess: i32,
    /// Consecutive ticks / total `MouseMoved` events received while pointer stayed frozen.
    frozen_move_ticks: u32,
    frozen_move_events: u32,
    /// Distinct frozen click bursts while a remote desktop host app is running.
    frozen_click_bursts: u32,
    frozen_click_first: Option<Instant>,
    frozen_click_last: Option<Instant>,
    /// Recent timestamps where the cursor bounced back to visible while we thought it was hidden.
    bounce_times: [Option<Instant>; 4],
    bounce_index: usize,
    /// Earliest time cursor hiding may resume.
    suspended_until: Option<Instant>,
    /// Whether the active suspension was triggered solely by synthetic remote input
    /// (allowing faster recovery once sustained local physical HID input resumes).
    recoverable_by_local_hid: bool,
    local_hid_since: Option<Instant>,
    local_hid_ticks: u32,
    last_breaker_trip: Option<Instant>,
    env: RemoteEnv,
    env_checked: Option<Instant>,
}

impl CursorGuard {
    fn suspend(&mut self, until: Instant, recoverable_by_local_hid: bool) {
        let fresh = self.suspended_until.is_none();
        if self.suspended_until.is_none_or(|prev| until > prev) {
            self.suspended_until = Some(until);
        }
        if !recoverable_by_local_hid {
            self.recoverable_by_local_hid = false;
        } else if fresh {
            self.recoverable_by_local_hid = true;
        }
        self.local_hid_since = None;
        self.local_hid_ticks = 0;
    }

    fn reset_frozen(&mut self) {
        self.frozen_move_ticks = 0;
        self.frozen_move_events = 0;
        self.frozen_click_bursts = 0;
        self.frozen_click_first = None;
        self.frozen_click_last = None;
    }

    fn trip_breaker(&mut self, now: Instant) {
        let escalated =
            self.last_breaker_trip.is_some_and(|t| now.saturating_duration_since(t) <= FREEZE_ESCALATION_WINDOW);
        self.last_breaker_trip = Some(now);
        let hold = if escalated { FREEZE_BREAKER_ESCALATED } else { FREEZE_BREAKER_HOLD };
        self.suspend(now + hold, false);
        self.reset_frozen();
    }

    fn observe(&mut self, sample: GuardSample) -> bool {
        let now = sample.now;
        if self.suspended_until.is_some_and(|until| now >= until) {
            self.suspended_until = None;
            self.recoverable_by_local_hid = false;
        }

        // Layer 1B: Active remote-desktop floating HUD / privacy overlay window.
        if sample.remote_env.session_overlay_active {
            self.suspend(now + REMOTE_OVERLAY_HOLD, false);
        }

        let pointer_moved = match (self.last_pointer, sample.pointer) {
            (Some(prev), Some(curr)) => prev.distance(curr) >= 0.5,
            _ => false,
        };
        if pointer_moved || !sample.cursor_hidden {
            self.reset_frozen();
        }

        if let Some(prev) = self.last_counters {
            let c_move = sample.counters.combined_moves.wrapping_sub(prev.combined_moves);
            let h_move = sample.counters.hid_moves.wrapping_sub(prev.hid_moves);
            let c_click = sample.counters.combined_clicks.wrapping_sub(prev.combined_clicks);
            let h_click = sample.counters.hid_clicks.wrapping_sub(prev.hid_clicks);

            // Layer 1A: Synthetic (non-HID) remote mouse input detection.
            // Signed excess naturally cancels a 1-event read-order skew across adjacent samples.
            let move_diff = (c_move as i64 - h_move as i64).clamp(-4, 16) as i32;
            let click_diff = (c_click as i64 - h_click as i64).clamp(-4, 16) as i32;
            self.move_excess = (self.move_excess + move_diff).clamp(-4, 16);
            self.click_excess = (self.click_excess + click_diff).clamp(-4, 16);

            let synthetic_move = c_move > h_move && h_move == 0 && self.move_excess >= 2;
            let synthetic_click = c_click > h_click && h_click == 0 && self.click_excess >= 1;
            if synthetic_move || synthetic_click {
                self.move_excess = 0;
                self.click_excess = 0;
                self.suspend(now + REMOTE_INPUT_HOLD, !sample.remote_env.session_overlay_active);
            } else {
                // Only clear residual negative read-order skew on balanced ticks so a
                // 1-event catch-up on the next tick is cancelled rather than misread.
                if c_move == h_move && self.move_excess < 0 {
                    self.move_excess = 0;
                }
                if c_click == h_click && self.click_excess < 0 {
                    self.click_excess = 0;
                }
                if h_move > 0
                    && c_move <= h_move
                    && c_click <= h_click
                    && self.suspended_until.is_some()
                    && self.recoverable_by_local_hid
                    && !sample.remote_env.session_overlay_active
                    && pointer_moved
                {
                    let since = *self.local_hid_since.get_or_insert(now);
                    self.local_hid_ticks = self.local_hid_ticks.saturating_add(1);
                    if self.local_hid_ticks >= 4 && now.saturating_duration_since(since) >= LOCAL_HID_RECOVERY {
                        self.suspended_until = None;
                        self.recoverable_by_local_hid = false;
                        self.local_hid_since = None;
                        self.local_hid_ticks = 0;
                    }
                }
            }

            // Layer 2A: Frozen-cursor circuit breaker.
            // Repeated `MouseMoved` events arriving while `CGEvent::location` stays frozen
            // inside the display interior indicates relative/locked cursor mode.
            if sample.cursor_hidden && !pointer_moved && sample.pointer_in_interior && c_move > 0 {
                self.frozen_move_ticks = self.frozen_move_ticks.saturating_add(1);
                self.frozen_move_events = self.frozen_move_events.saturating_add(c_move);
                if self.frozen_move_ticks >= 2 && self.frozen_move_events >= 4 {
                    self.trip_breaker(now);
                }
            }

            // Layer 2C: Remote-app-aware frozen-click recovery probe.
            // If a remote host app is running and repeated separate click bursts arrive
            // with zero pointer movement while we hide the cursor, unhide to free the mouse.
            if sample.cursor_hidden && !pointer_moved && sample.remote_env.host_app_running && c_click > 0 {
                let distinct_burst =
                    self.frozen_click_last.is_none_or(|last| now.saturating_duration_since(last) >= CLICK_BURST_GAP);
                if distinct_burst {
                    let first = *self.frozen_click_first.get_or_insert(now);
                    self.frozen_click_last = Some(now);
                    self.frozen_click_bursts = self.frozen_click_bursts.saturating_add(1);
                    if self.frozen_click_bursts >= 3 && now.saturating_duration_since(first) >= Duration::from_secs(1) {
                        self.suspend(now + CLICK_PROBE_HOLD, false);
                        self.reset_frozen();
                    }
                }
            }
        }

        // Layer 2B: Repeated cursor visibility bounce backoff (e.g., Mission Control or
        // remote desktop daemon fighting `CGDisplayHideCursor`).
        if sample.cursor_hidden && sample.cursor_bounced_visible {
            self.bounce_times[self.bounce_index] = Some(now);
            self.bounce_index = (self.bounce_index + 1) % self.bounce_times.len();
            let recent_bounces = self
                .bounce_times
                .iter()
                .filter(|t| t.is_some_and(|t| now.saturating_duration_since(t) <= VISIBILITY_FIGHT_WINDOW))
                .count();
            if recent_bounces >= self.bounce_times.len() {
                self.bounce_times = [None; 4];
                self.suspend(now + VISIBILITY_FIGHT_HOLD, false);
            }
        }

        self.last_counters = Some(sample.counters);
        self.last_pointer = sample.pointer;

        self.suspended_until.is_none_or(|until| now >= until)
    }

    fn poll(&mut self, now: Instant, cursor_hidden: bool, cursor_bounced_visible: bool) -> bool {
        if self.env_checked.is_none_or(|checked| now.saturating_duration_since(checked) >= REMOTE_ENV_CHECK) {
            self.env_checked = Some(now);
            self.env = probe_remote_env();
        }
        let current_pointer = pointer();
        let pointer_in_interior = current_pointer.is_some_and(pointer_in_display_interior);
        self.observe(GuardSample {
            now,
            counters: event_counters(),
            pointer: current_pointer,
            pointer_in_interior,
            cursor_hidden,
            cursor_bounced_visible,
            remote_env: self.env,
        })
    }
}

/// Takes the arrow off the screen, and only the arrow: a text or resize cursor
/// says something the cat does not.
#[derive(Default)]
pub struct Arrow {
    hidden: bool,
    own: Option<(i64, i64, i64, i64, usize)>,
    guard: CursorGuard,
}

impl Arrow {
    /// See `POINT_IS_CURSOR`.
    pub fn wants_point(&self, _scale: f64) -> Option<u32> {
        None
    }

    pub fn set_point(&mut self, _side: u32, _pixels: Vec<u8>) {}

    /// Hides the arrow if it is `wanted`, and says whether the caller has to
    /// draw the point instead.
    pub fn replace(&mut self, wanted: bool) -> bool {
        let bounced_visible = self.hidden && visible();
        let allow_hide = self.guard.poll(Instant::now(), self.hidden, bounced_visible);
        if wanted && allow_hide && self.is_current() {
            self.hide(bounced_visible);
        } else {
            self.show();
        }
        self.hidden
    }

    /// Whether the system shows the arrow now, or would.
    fn is_current(&mut self) -> bool {
        if MainThreadMarker::new().is_none() {
            return false;
        }
        let own = *self.own.get_or_insert_with(|| signature(&NSCursor::arrowCursor()));
        #[expect(deprecated, reason = "nothing else tells what other apps set")]
        NSCursor::currentSystemCursor().is_none_or(|c| {
            // Skip expensive TIFF encoding whenever hotspot/size already rule out the arrow cursor.
            let geom = cursor_geom(&c);
            geom == (own.0, own.1, own.2, own.3) && c.image().TIFFRepresentation().map_or(0, |d| d.length()) == own.4
        })
    }

    fn hide(&mut self, already_visible: bool) {
        if !may_hide() {
            return;
        }
        let display = CGMainDisplayID();
        if self.hidden {
            // The system brings it back as apps come to the front and the Dock
            // or Mission Control shows. Hides are counted, so undo ours first.
            if !already_visible {
                return;
            }
            CGDisplayShowCursor(display);
        }
        self.hidden = CGDisplayHideCursor(display) == CGError::Success;
    }

    pub fn show(&mut self) {
        if self.hidden {
            CGDisplayShowCursor(CGMainDisplayID());
            self.hidden = false;
        }
        self.guard.reset_frozen();
    }
}

impl Drop for Arrow {
    fn drop(&mut self) {
        self.show();
    }
}

#[test]
fn only_volume_key_down_produces_feedback() {
    assert_eq!(media_key(0x0a00), Some(Change::Up));
    assert_eq!(media_key(0x10a01), Some(Change::Down));
    assert_eq!(media_key(0x70a00), Some(Change::ToggleMute));
    for key in [-1, 0x0b00, 0x70a01, 0x100a00] {
        assert_eq!(media_key(key), None);
    }
}

#[test]
fn one_press_has_one_start_even_when_button_state_and_count_arrive_apart() {
    for samples in [
        [(7, true), (7, false), (8, false), (8, false)],
        [(8, false), (8, true), (8, false), (8, false)],
        [(8, true), (8, false), (8, true), (8, false)],
        [(8, true), (8, true), (8, true), (8, false)],
    ] {
        let mut button = Button::new(7);
        let mut last = false;
        let mut starts = 0;
        for (count, held) in samples {
            let down = button.sample(count, held);
            starts += usize::from(down && !last);
            last = down;
        }
        assert_eq!(starts, 1);
    }
}

#[test]
fn fast_second_press_gets_a_release_even_if_both_polls_saw_a_held_button() {
    let mut button = Button::new(7);
    assert!(button.sample(8, true));
    assert!(button.sample(8, true));
    assert!(!button.sample(9, true));
    assert!(button.sample(9, false));
    assert!(!button.sample(9, false));
}

#[test]
fn popup_menu_layer_and_bounds_match_context_menus() {
    assert!(is_popup_menu_layer(kCGPopUpMenuWindowLevel));
    assert!(is_popup_menu_layer(kCGPopUpMenuWindowLevel + 1));
    assert!(!is_popup_menu_layer(0));
    assert!(!is_popup_menu_layer(24));
    assert!(!is_popup_menu_layer(LEVEL as i32));

    assert!(is_popup_menu_bounds(100.0, 200.0, 220.0, 320.0, dvec2(150.0, 250.0)));
    assert!(!is_popup_menu_bounds(100.0, 200.0, 220.0, 320.0, dvec2(90.0, 250.0)));
    // Tiny helpers and fullscreen overlays are ignored.
    assert!(!is_popup_menu_bounds(100.0, 200.0, 12.0, 12.0, dvec2(105.0, 205.0)));
    assert!(!is_popup_menu_bounds(0.0, 0.0, 1440.0, 900.0, dvec2(500.0, 400.0)));
    let cocoa = cg_to_cocoa(dvec2(320.0, 240.0), 1440.0);
    assert_eq!((cocoa.x, cocoa.y), (320.0, 1200.0));

    // Exercise the live CoreGraphics window list query safely against an off-screen point,
    // and verify that `kCGWindowLayer` / `kCGWindowBounds` actually decode from system windows.
    assert!(!over_menu(dvec2(-10_000.0, -10_000.0)));
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    if let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID)
        && list.count() > 0
    {
        let mut decoded = 0;
        for i in 0..list.count() {
            let dict_ptr = unsafe { list.value_at_index(i) };
            if dict_ptr.is_null() {
                continue;
            }
            let dict: &CFDictionary = unsafe { &*dict_ptr.cast() };
            let layer = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowLayer).cast());
                (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
            };
            let bounds = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowBounds).cast());
                if ptr.is_null() {
                    None
                } else {
                    let mut rect = CGRect::default();
                    let bounds_dict: &CFDictionary = &*ptr.cast();
                    CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut rect).then_some(rect)
                }
            };
            if layer.is_some() && bounds.is_some() {
                decoded += 1;
            }
        }
        assert!(decoded > 0, "expected to decode at least one CoreGraphics window entry");
    }
}

#[test]
fn launch_agent_plist_escapes_xml_and_sets_interactive_run_at_load() {
    let plist = render_launch_agent_plist("/Applications/Paw & <Cursor>.app/Contents/MacOS/PawCursor");
    assert!(plist.contains("<string>local.pawcursor</string>"));
    assert!(plist.contains("<key>AssociatedBundleIdentifiers</key>"));
    assert!(plist.contains("<string>/Applications/Paw &amp; &lt;Cursor&gt;.app/Contents/MacOS/PawCursor</string>"));
    assert!(plist.contains("<key>RunAtLoad</key>\n  <true/>"));
    assert!(plist.contains("<key>ProcessType</key>\n  <string>Interactive</string>"));
}

#[test]
fn fullscreen_rect_checks_distinguish_fullscreen_from_maximized_windows() {
    use objc2_core_foundation::CGSize;
    let display = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: 1512.0, height: 982.0 } };
    let full = display;
    let below_notch = CGRect { origin: CGPoint { x: 0.0, y: 38.0 }, size: CGSize { width: 1512.0, height: 944.0 } };
    let normal = CGRect { origin: CGPoint { x: 0.0, y: 38.0 }, size: CGSize { width: 1512.0, height: 870.0 } };
    let menubar = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: 1512.0, height: 37.0 } };

    assert!(covers_display(full, display));
    assert!(!covers_display(below_notch, display));
    assert!(covers_below_notch(below_notch, display));
    assert!(!covers_below_notch(normal, display));
    assert!(is_menubar_on_display(menubar, display));
    assert!(is_fullscreen_candidate_layer(0));
    assert!(is_fullscreen_candidate_layer(1000));
    // Dock (20), Menubar (24), Desktop (< 0), and our own overlay (2001) are never fullscreen apps.
    assert!(!is_fullscreen_candidate_layer(20));
    assert!(!is_fullscreen_candidate_layer(24));
    assert!(!is_fullscreen_candidate_layer(-1));
    assert!(!is_fullscreen_candidate_layer(LEVEL as i32));
}

#[test]
fn remote_host_names_and_overlay_layers_classify_uu_remote_and_ignore_tray_icons() {
    assert!(is_remote_host_name("com.netease.uuremote"));
    assert!(is_remote_host_name("UU远程"));
    assert!(is_remote_host_name("GameViewer"));
    assert!(is_remote_host_name("com.youqu.todesk.mac"));
    assert!(is_remote_host_name("com.oray.sunlogin.macclient"));
    assert!(is_remote_host_name("com.carriez.rustdesk"));
    assert!(is_remote_host_name("tv.parsec.www"));
    assert!(is_remote_host_name("screensharingd"));
    assert!(!is_remote_host_name("com.apple.Safari"));
    assert!(!is_remote_host_name("Google Chrome"));

    // Floating remote-control HUD / privacy curtain layers count as active overlays.
    assert!(is_remote_overlay_layer(3));
    assert!(is_remote_overlay_layer(8));
    assert!(is_remote_overlay_layer(1000));
    // Normal windows, Dock, Menubar, tray status icons (25), popup menus, and our own layer do not.
    assert!(!is_remote_overlay_layer(0));
    assert!(!is_remote_overlay_layer(20));
    assert!(!is_remote_overlay_layer(24));
    assert!(!is_remote_overlay_layer(25));
    assert!(!is_remote_overlay_layer(kCGPopUpMenuWindowLevel));
    assert!(!is_remote_overlay_layer(LEVEL as i32));
}

#[test]
fn cursor_guard_allows_local_hid_input_even_with_one_event_read_skew() {
    let mut guard = CursorGuard::default();
    let t0 = Instant::now();
    let mut counters = EventCounters { combined_moves: 100, hid_moves: 100, combined_clicks: 10, hid_clicks: 10 };
    let sample = |dt_ms, counters, x, y| GuardSample {
        now: t0 + Duration::from_millis(dt_ms),
        counters,
        pointer: Some(dvec2(x, y)),
        pointer_in_interior: true,
        cursor_hidden: true,
        cursor_bounced_visible: false,
        remote_env: RemoteEnv { host_app_running: true, session_overlay_active: false },
    };

    assert!(guard.observe(sample(0, counters, 400.0, 300.0)));
    // Physical HID click + move arrives between reading combined and hid (`hid` leads by 1).
    counters.combined_moves += 5;
    counters.hid_moves += 6;
    counters.hid_clicks += 1;
    assert!(guard.observe(sample(120, counters, 420.0, 300.0)));
    // Next tick: combined catches up by 1 on both move and click — must NOT false-trigger.
    counters.combined_moves += 1;
    counters.combined_clicks += 1;
    assert!(guard.observe(sample(240, counters, 424.0, 300.0)));
}

#[test]
fn cursor_guard_pauses_on_synthetic_remote_input_and_recovers_on_sustained_local_hid() {
    let mut guard = CursorGuard::default();
    let t0 = Instant::now();
    let mut counters = EventCounters { combined_moves: 10, hid_moves: 10, combined_clicks: 1, hid_clicks: 1 };
    let mk = |dt_ms, counters, x, hidden| GuardSample {
        now: t0 + Duration::from_millis(dt_ms),
        counters,
        pointer: Some(dvec2(x, 300.0)),
        pointer_in_interior: true,
        cursor_hidden: hidden,
        cursor_bounced_visible: false,
        remote_env: RemoteEnv::default(),
    };

    assert!(guard.observe(mk(0, counters, 400.0, true)));
    // Remote desktop injects synthetic mouse moves (`combined` advances, `hid` stays still).
    counters.combined_moves += 4;
    assert!(!guard.observe(mk(120, counters, 450.0, true)));
    // Still paused shortly afterwards.
    assert!(!guard.observe(mk(1000, counters, 450.0, false)));

    // User returns to local Mac and moves physical mouse for > 2s across 4+ ticks.
    for step in 1..=5 {
        counters.combined_moves += 5;
        counters.hid_moves += 5;
        let allowed = guard.observe(mk(1500 + step * 600, counters, 450.0 + step as f64 * 12.0, false));
        if step < 4 {
            assert!(!allowed, "should wait for sustained local HID motion before resuming");
        } else if step == 5 {
            assert!(allowed, "should recover after sustained pure local HID motion");
        }
    }
}

#[test]
fn cursor_guard_trips_freeze_breaker_on_locked_relative_moves_and_ignores_screen_edges() {
    let mut guard = CursorGuard::default();
    let t0 = Instant::now();
    let mut counters = EventCounters::default();
    let mk = |dt_ms, counters, in_interior, hidden| GuardSample {
        now: t0 + Duration::from_millis(dt_ms),
        counters,
        pointer: Some(dvec2(500.0, 400.0)),
        pointer_in_interior: in_interior,
        cursor_hidden: hidden,
        cursor_bounced_visible: false,
        remote_env: RemoteEnv::default(),
    };

    assert!(guard.observe(mk(0, counters, false, true)));
    // Pushing physical mouse into a display edge must never trip the breaker.
    for step in 1..=5 {
        counters.combined_moves += 6;
        counters.hid_moves += 6;
        assert!(guard.observe(mk(step * 120, counters, false, true)));
    }

    // Inside screen interior: moves keep arriving while pointer stays completely frozen.
    counters.combined_moves += 3;
    counters.hid_moves += 3;
    assert!(guard.observe(mk(720, counters, true, true)));
    counters.combined_moves += 3;
    counters.hid_moves += 3;
    assert!(!guard.observe(mk(840, counters, true, true)));

    // After first hold expires, a repeat freeze escalates to the longer hold.
    let after_first = 840 + FREEZE_BREAKER_HOLD.as_millis() as u64 + 100;
    assert!(guard.observe(mk(after_first, counters, true, true)));
    counters.combined_moves += 3;
    counters.hid_moves += 3;
    assert!(guard.observe(mk(after_first + 120, counters, true, true)));
    counters.combined_moves += 3;
    counters.hid_moves += 3;
    assert!(!guard.observe(mk(after_first + 240, counters, true, true)));
    assert!(!guard.observe(mk(
        after_first + 240 + FREEZE_BREAKER_HOLD.as_millis() as u64 + 1000,
        counters,
        true,
        false,
    )));
}

#[test]
fn cursor_guard_backs_off_on_visibility_fight_and_remote_frozen_clicks() {
    let mut guard = CursorGuard::default();
    let t0 = Instant::now();
    let counters = EventCounters::default();
    for step in 0..4 {
        let allowed = guard.observe(GuardSample {
            now: t0 + Duration::from_millis(step * 150),
            counters,
            pointer: Some(dvec2(500.0, 400.0)),
            pointer_in_interior: true,
            cursor_hidden: true,
            cursor_bounced_visible: true,
            remote_env: RemoteEnv::default(),
        });
        assert_eq!(allowed, step < 3);
    }

    // Remote-app-aware frozen-click probe: ignores a fast double-click, trips on 3 spaced clicks.
    let mut click_guard = CursorGuard::default();
    let mut c = EventCounters::default();
    let click_sample = |dt_ms, c, host_app_running| GuardSample {
        now: t0 + Duration::from_millis(dt_ms),
        counters: c,
        pointer: Some(dvec2(600.0, 350.0)),
        pointer_in_interior: true,
        cursor_hidden: true,
        cursor_bounced_visible: false,
        remote_env: RemoteEnv { host_app_running, session_overlay_active: false },
    };
    assert!(click_guard.observe(click_sample(0, c, true)));
    c.combined_clicks += 1;
    c.hid_clicks += 1;
    assert!(click_guard.observe(click_sample(120, c, true)));
    // Second click 150ms later is part of a double-click burst — does not count as a new burst.
    c.combined_clicks += 1;
    c.hid_clicks += 1;
    assert!(click_guard.observe(click_sample(270, c, true)));
    // Second distinct burst at 700ms.
    c.combined_clicks += 1;
    c.hid_clicks += 1;
    assert!(click_guard.observe(click_sample(700, c, true)));
    // Third distinct burst at 1300ms (> 1s span) with zero pointer motion -> unhides cursor.
    c.combined_clicks += 1;
    c.hid_clicks += 1;
    assert!(!click_guard.observe(click_sample(1300, c, true)));
}
