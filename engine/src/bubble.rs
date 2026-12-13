//! The speech bubble a reminder appears in: its picture and its window.

use windows::Win32::Foundation::{HINSTANCE, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DT_CALCRECT, DT_CENTER,
    DT_NOPREFIX, DeleteObject, DrawTextW, FW_NORMAL, FW_SEMIBOLD, GdiFlush, HFONT,
    OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::core::{Result, w};

use crate::pack::Frame;
use crate::pet::PetWindow;
use crate::surface::Surface;

// BGRA, as the DIB stores it, and COLORREF (0x00BBGGRR) for the text.
const PAPER: u32 = 0xFFFF_FBF2;
const EDGE: u32 = 0xFF4A_2E20;
const BUTTON: u32 = 0xFFF4_D9B8;
const INK: u32 = 0x0020_2E4A;

/// Where a click landed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Done,
    Snooze,
    Elsewhere,
}

pub struct Bubble {
    /// Its anchor is the tip of the tail.
    frame: Frame,
    done: RECT,
    snooze: RECT,
    view: PetWindow,
}

impl Bubble {
    /// A hidden bubble showing `message`, sized to fit it.
    pub fn create(instance: HINSTANCE, message: &str) -> Result<Bubble> {
        let (frame, done, snooze) = picture(message)?;
        let view = PetWindow::bubble(instance, frame.width, frame.height)?;
        Ok(Bubble {
            frame,
            done,
            snooze,
            view,
        })
    }

    pub fn width(&self) -> i32 {
        self.frame.width
    }

    pub fn height(&self) -> i32 {
        self.frame.height
    }

    /// Show it with the tip of its tail at `tip`.
    pub fn draw(&mut self, tip: POINT) -> Result<()> {
        self.view.draw(0, &self.frame, false, tip)
    }

    pub fn show(&self, visible: bool) {
        self.view.show(visible);
    }

    pub fn raise(&self) {
        self.view.raise();
    }

    /// What is at a point of the window.
    pub fn spot(&self, x: i32, y: i32) -> Spot {
        let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if inside(&self.done) {
            Spot::Done
        } else if inside(&self.snooze) {
            Spot::Snooze
        } else {
            Spot::Elsewhere
        }
    }
}

struct Font(HFONT);

impl Font {
    fn new(height: i32, weight: u32) -> Font {
        // SAFETY: the face name is a static literal.
        Font(unsafe {
            CreateFontW(
                -height,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            )
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: the font is not selected into any DC by now.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// Draw `text` in `area`, or with `measure`, grow `area` to fit it.
fn write(surface: &Surface, font: &Font, text: &str, area: &mut RECT, measure: bool) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut format = DT_CENTER | DT_NOPREFIX;
    if measure {
        format |= DT_CALCRECT;
    }
    // SAFETY: the DC lives as long as `surface`, and the font is selected back
    // out before this returns.
    unsafe {
        let previous = SelectObject(surface.dc(), font.0.into());
        SetBkMode(surface.dc(), TRANSPARENT);
        SetTextColor(surface.dc(), windows::Win32::Foundation::COLORREF(INK));
        DrawTextW(surface.dc(), &mut wide, area, format);
        SelectObject(surface.dc(), previous);
    }
}

/// The bubble's pixels, and where its two buttons are.
fn picture(message: &str) -> Result<(Frame, RECT, RECT)> {
    // SAFETY: a plain query.
    let dpi = unsafe { GetDpiForSystem() } as i32;
    let size = |at_96: i32| at_96 * dpi / 96;
    let (pad, gap, border, tail) = (size(12), size(8), size(2).max(1), size(9));
    let message_font = Font::new(size(15), FW_SEMIBOLD.0);
    let button_font = Font::new(size(13), FW_NORMAL.0);
    let labels = ["Done", "Snooze 10 min"];

    // Measure on a throwaway surface, then make one of the right size.
    let ruler = Surface::new(1, 1)?;
    let measure = |font: &Font, text: &str| {
        let mut area = RECT::default();
        write(&ruler, font, text, &mut area, true);
        (area.right, area.bottom)
    };
    let text = measure(&message_font, message);
    let buttons = labels.map(|label| {
        let (width, height) = measure(&button_font, label);
        (width + 2 * gap, height + gap)
    });
    let row = buttons[0].0 + gap + buttons[1].0;
    let width = text.0.max(row) + 2 * pad;
    let body = pad + text.1 + gap + buttons[0].1 + pad;
    let height = body + tail;

    let mut surface = Surface::new(width, height)?;
    let left = (width - row) / 2;
    let top = pad + text.1 + gap;
    let done = RECT {
        left,
        top,
        right: left + buttons[0].0,
        bottom: top + buttons[0].1,
    };
    let snooze = RECT {
        left: done.right + gap,
        right: done.right + gap + buttons[1].0,
        ..done
    };

    // The shapes first: a rounded box, its tail and the two buttons.
    let radius = size(10);
    let in_box = |x: i32, y: i32, inset: i32| {
        let (right, bottom, r) = (width - inset, body - inset, radius - inset);
        if x < inset || y < inset || x >= right || y >= bottom {
            return false;
        }
        let dx = (inset + r - x).max(x - (right - 1 - r)).max(0);
        let dy = (inset + r - y).max(y - (bottom - 1 - r)).max(0);
        dx * dx + dy * dy <= r * r
    };
    let in_tail = |x: i32, y: i32, inset: i32| {
        let down = y - (body - border);
        down >= 0 && y < height - inset && (x - width / 2).abs() < tail - down.min(tail) - inset + 1
    };
    let in_button = |x: i32, y: i32| {
        [done, snooze]
            .iter()
            .any(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    };
    let mut shape = vec![0u32; (width * height) as usize];
    for y in 0..height {
        for x in 0..width {
            let inner = in_box(x, y, border) || in_tail(x, y, border);
            let colour = if inner && in_button(x, y) {
                BUTTON
            } else if inner {
                PAPER
            } else if in_box(x, y, 0) || in_tail(x, y, 0) {
                EDGE
            } else {
                0
            };
            shape[(y * width + x) as usize] = colour;
        }
    }
    surface.pixels().copy_from_slice(&shape);

    // Then the words.
    let mut area = RECT {
        left: pad,
        top: pad,
        right: width - pad,
        bottom: pad + text.1,
    };
    write(&surface, &message_font, message, &mut area, false);
    for (button, label) in [done, snooze].into_iter().zip(labels) {
        let mut area = RECT {
            top: button.top + gap / 2,
            ..button
        };
        write(&surface, &button_font, label, &mut area, false);
    }
    // SAFETY: lets the drawing finish before the pixels are read.
    let _ = unsafe { GdiFlush() };

    // GDI leaves the alpha of what it draws at zero: restore it from the shape.
    let pixels = surface
        .pixels()
        .iter()
        .zip(&shape)
        .map(
            |(&drawn, &under)| {
                if under == 0 { 0 } else { drawn | 0xFF00_0000 }
            },
        )
        .collect();
    let frame = Frame {
        width,
        height,
        anchor: (width / 2, height),
        pixels,
    };
    Ok((frame, done, snooze))
}
