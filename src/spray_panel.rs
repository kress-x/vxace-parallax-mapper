// The panel under the toolbar's Spray Size button: a bar for the size of the
// circle and one for the space between the objects. While it is open, the map
// shows the circle. It closes when the user clicks anywhere else.

use crate::mapper;
use crate::spray::{self, Settings};
use crate::sys::*;
use crate::ui::{self, add_tips, register, Area, Canvas};
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const CLASS_NAME: &str = "VxAceParallaxMapperSpray";
const PAD: i32 = 6;
const GAP: i32 = 5;
/// A bar's width and height, and the panel's.
const BAR: (i32, i32) = (228, 26);
const PANEL: (i32, i32) = (BAR.0 + 2 * PAD, 2 * BAR.1 + GAP + 2 * PAD);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Size,
    Spacing,
}

const PARTS: [Part; 2] = [Part::Size, Part::Spacing];

impl Part {
    fn area(self) -> Area {
        (PAD, PAD + self as i32 * (BAR.1 + GAP), BAR.0, BAR.1)
    }

    fn at(x: i32, y: i32) -> Option<Part> {
        let inside = |(left, top, w, h): Area| (left..left + w).contains(&x) && (top..top + h).contains(&y);
        PARTS.into_iter().find(|p| inside(p.area()))
    }

    /// Its first and last values, and how far apart the values are.
    fn values(self) -> (i32, i32, i32) {
        let (range, step) = match self {
            Part::Size => (spray::SIZE, 1),
            Part::Spacing => (spray::SPACING, spray::SPACING_STEP),
        };
        (*range.start(), *range.end(), step)
    }

    fn of(self, settings: &mut Settings) -> &mut i32 {
        match self {
            Part::Size => &mut settings.size,
            Part::Spacing => &mut settings.spacing,
        }
    }

    /// The value that the bar has with the mouse at `x`.
    fn value_at(self, x: i32) -> i32 {
        let (first, last, step) = self.values();
        let part = ((x - PAD) as f32 / (BAR.0 - 1) as f32).clamp(0.0, 1.0);
        first + (part * ((last - first) / step) as f32).round() as i32 * step
    }

    fn tip(self) -> &'static str {
        match self {
            Part::Size => "How wide the circle is.\nOn the map, + and - change it too.",
            Part::Spacing => "How far apart the objects are.\nAt 100% they stand side by side. Less makes them overlap.",
        }
    }
}

fn render(mut settings: Settings, over: Option<Part>) -> Canvas {
    let mut c = Canvas::new(PANEL.0, PANEL.1);
    c.fill(0, 0, PANEL.0, PANEL.1, ui::BORDER);
    c.gradient(1, 1, PANEL.0 - 2, PANEL.1 - 2, 0xffffff, 0xeef5ff);
    for part in PARTS {
        let value = *part.of(&mut settings);
        let (name, text) = match part {
            Part::Size if value == 1 => ("Size", "1 tile".into()),
            Part::Size => ("Size", format!("{value} tiles")),
            Part::Spacing => ("Spacing", format!("{value}%")),
        };
        let (first, last, _) = part.values();
        ui::bar(&mut c, part.area(), name, &text, (value - first) as f32 / (last - first) as f32, over == Some(part));
    }
    c
}

/// When the panel last closed, in GetTickCount's milliseconds.
static CLOSED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// What is under the mouse, and what the mouse holds down.
    static HOVER: Cell<Option<Part>> = const { Cell::new(None) };
    static PRESSED: Cell<Option<Part>> = const { Cell::new(None) };
    static TRACKING: Cell<bool> = const { Cell::new(false) };
}

pub unsafe fn install() {
    register(CLASS_NAME, 0, window_proc);
}

/// True when the press that the caller handles closed the panel.
pub fn just_closed() -> bool {
    unsafe { GetTickCount() }.wrapping_sub(CLOSED.load(Relaxed)) < 200
}

/// Opens the panel for the main window `frame` with its top left corner at
/// `corner` on the screen, or farther left if it is too wide for `frame`.
pub unsafe fn open(frame: HWND, corner: POINT) {
    HOVER.set(None);
    PRESSED.set(None);
    TRACKING.set(false);
    let mut over = RECT::default();
    GetWindowRect(frame, &mut over);
    let x = corner.x.min(over.right - PANEL.0 - 10).max(over.left);
    let window = CreateWindowExW(0, wide(CLASS_NAME).as_ptr(), core::ptr::null(), WS_POPUP, x, corner.y, PANEL.0, PANEL.1, frame, core::ptr::null_mut(), crate::self_module(), core::ptr::null());
    if window.is_null() {
        return;
    }
    let tips = PARTS.map(|part| {
        let (x, y, w, h) = part.area();
        (RECT { left: x, top: y, right: x + w, bottom: y + h }, part.tip())
    });
    // The panel owns the tooltips, which go with it.
    add_tips(window, &tips);
    mapper::preview_spray(true);
    ShowWindow(window, SW_SHOW);
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    match catch_unwind(AssertUnwindSafe(|| handle(hwnd, msg, wparam, lparam))) {
        Ok(Some(result)) => result,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn handle(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
    let (x, y) = (lparam as i16 as i32, (lparam >> 16) as i16 as i32);
    let repaint = || InvalidateRect(hwnd, core::ptr::null(), 0);
    let slide = |part: Part| {
        let mut settings = mapper::spray();
        *part.of(&mut settings) = part.value_at(x);
        mapper::set_spray(settings);
        repaint();
    };
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = core::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            render(mapper::spray(), PRESSED.get().or(HOVER.get())).show(dc);
            EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return Some(1),
        WM_ACTIVATE => {
            // The main window looks active while the panel is open.
            let frame = GetWindow(hwnd, GW_OWNER);
            if wparam & 0xffff != 0 {
                SendMessageW(frame, WM_NCACTIVATE, 1, 0);
            } else {
                CLOSED.store(GetTickCount(), Relaxed);
                if lparam as HWND != frame {
                    SendMessageW(frame, WM_NCACTIVATE, 0, 0);
                }
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            return None;
        }
        WM_DESTROY => {
            mapper::preview_spray(false);
            return None;
        }
        WM_KEYDOWN if [VK_ESCAPE, VK_RETURN].contains(&wparam) => {
            DestroyWindow(hwnd);
            mapper::focus_view();
        }
        WM_KEYDOWN => {
            mapper::resize_spray(mapper::spray_key(wparam)?);
            repaint();
        }
        WM_MOUSEMOVE => {
            if !TRACKING.replace(true) {
                let mut track = TRACKMOUSEEVENT { size: core::mem::size_of::<TRACKMOUSEEVENT>() as u32, flags: TME_LEAVE, hwnd, hover_time: 0 };
                TrackMouseEvent(&mut track);
            }
            let part = Part::at(x, y);
            if HOVER.replace(part) != part {
                repaint();
            }
            if let Some(part) = PRESSED.get() {
                slide(part);
            }
        }
        WM_MOUSELEAVE => {
            TRACKING.set(false);
            HOVER.set(None);
            repaint();
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if let Some(part) = Part::at(x, y) {
                PRESSED.set(Some(part));
                SetCapture(hwnd);
                slide(part);
            }
        }
        WM_LBUTTONUP if PRESSED.get().is_some() => {
            // That ends with WM_CAPTURECHANGED.
            ReleaseCapture();
        }
        WM_CAPTURECHANGED => {
            PRESSED.set(None);
            repaint();
        }
        _ => return None,
    }
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_goes_from_its_first_value_to_its_last() {
        let ends = |part: Part| [-50, PAD, PAD + BAR.0 - 1, 900].map(|x| part.value_at(x));
        assert_eq!((ends(Part::Size), ends(Part::Spacing)), ([1, 1, 20, 20], [50, 50, 300, 300]));
        assert!((0..BAR.0).all(|x| Part::Spacing.value_at(PAD + x) % 10 == 0));
    }

    #[test]
    fn the_mouse_finds_each_bar() {
        for part in PARTS {
            let (x, y, w, h) = part.area();
            assert_eq!((Part::at(x, y), Part::at(x + w - 1, y + h - 1)), (Some(part), Some(part)));
            assert!(x + w <= PANEL.0 && y + h <= PANEL.1);
        }
        assert_eq!(Part::at(1, 1), None);
    }

    /// cargo test preview_spray_panel -- --ignored
    #[test]
    #[ignore]
    fn preview_spray_panel() {
        render(Settings::default(), Some(Part::Size)).save("target/spray_panel.png");
        render(Settings { size: 1, spacing: 300 }, None).save("target/spray_panel_ends.png");
    }
}
