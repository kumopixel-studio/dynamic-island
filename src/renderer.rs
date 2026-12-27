//! Hardware-accelerated Direct3D 11 + DirectComposition + Direct2D + DirectWrite renderer.

use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_CREATION_PROPERTIES, D2D1_DEBUG_LEVEL_NONE, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT, D2D1_THREADING_MODE_SINGLE_THREADED,
    D2D1CreateDevice, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{HSTRING, Interface, Result, w};

use crate::spring::{CANVAS_H, CANVAS_W, Rect, expanded_buttons};
use crate::state::{IslandState, IslandView, RgbaImage, truncate_chars};
use crate::system::local_time_strings;

const fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

const fn hex(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    rgba(r, g, b, a)
}

fn to_d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

pub struct Renderer {
    _d3d_device: ID3D11Device,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    _dwrite: IDWriteFactory,

    fmt_title: IDWriteTextFormat,
    fmt_subtitle: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_small_center: IDWriteTextFormat,
    fmt_small_right: IDWriteTextFormat,
    fmt_clock: IDWriteTextFormat,
    fmt_icon: IDWriteTextFormat,

    target_bmp: Option<ID2D1Bitmap1>,
    thumb_id: u64,
    thumb_bmp: Option<ID2D1Bitmap1>,
    dpi: f32,
}

impl Renderer {
    pub fn new(hwnd: HWND, dpi: f32) -> Result<Self> {
        unsafe {
            let d3d_device = create_d3d_device()?;
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;

            let scale = dpi / 96.0;
            let px_w = (CANVAS_W * scale).round().max(1.0) as u32;
            let px_h = (CANVAS_H * scale).round().max(1.0) as u32;

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: px_w,
                Height: px_h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swap_chain = dxgi_factory.CreateSwapChainForComposition(&d3d_device, &sc_desc, None)?;

            let d2d_props = D2D1_CREATION_PROPERTIES {
                threadingMode: D2D1_THREADING_MODE_SINGLE_THREADED,
                debugLevel: D2D1_DEBUG_LEVEL_NONE,
                options: D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
            };
            let d2d_device = D2D1CreateDevice(&dxgi_device, Some(&d2d_props))?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetDpi(dpi, dpi);

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let fmt_title = make_format(&dwrite, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_subtitle = make_format(&dwrite, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?;
            let fmt_small = make_format(&dwrite, 11.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            let fmt_small_center = make_format(&dwrite, 11.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            fmt_small_center.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let fmt_small_right = make_format(&dwrite, 11.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            fmt_small_right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            let fmt_clock = make_format(&dwrite, 22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_icon = make_format(&dwrite, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            fmt_icon.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;

            let mut renderer = Self {
                _d3d_device: d3d_device,
                _d2d_device: d2d_device,
                d2d_ctx,
                swap_chain,
                dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                _dwrite: dwrite,
                fmt_title,
                fmt_subtitle,
                fmt_small,
                fmt_small_center,
                fmt_small_right,
                fmt_clock,
                fmt_icon,
                target_bmp: None,
                thumb_id: 0,
                thumb_bmp: None,
                dpi,
            };
            renderer.bind_target_bitmap()?;
            Ok(renderer)
        }
    }

    pub fn resize_for_dpi(&mut self, dpi: f32) -> Result<()> {
        if (dpi - self.dpi).abs() < 0.5 {
            return Ok(());
        }
        self.dpi = dpi;
        let scale = dpi / 96.0;
        let px_w = (CANVAS_W * scale).round().max(1.0) as u32;
        let px_h = (CANVAS_H * scale).round().max(1.0) as u32;

        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.target_bmp = None;
            self.swap_chain.ResizeBuffers(
                2,
                px_w,
                px_h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            self.d2d_ctx.SetDpi(dpi, dpi);
            self.bind_target_bitmap()?;
            self.dcomp_device.Commit()?;
        }
        Ok(())
    }

    fn bind_target_bitmap(&mut self) -> Result<()> {
        unsafe {
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let bmp = self.d2d_ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.d2d_ctx.SetTarget(&bmp);
            self.target_bmp = Some(bmp);
            Ok(())
        }
    }

    fn sync_thumbnail(&mut self, id: u64, img: Option<&RgbaImage>) {
        if id == self.thumb_id {
            return;
        }
        self.thumb_id = id;
        self.thumb_bmp = None;
        let Some(img) = img else {
            return;
        };
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: Default::default(),
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                width: img.width,
                height: img.height,
            };
            let pitch = img.width * 4;
            if let Ok(bmp) = self
                .d2d_ctx
                .CreateBitmap(size, Some(img.bgra.as_ptr().cast()), pitch, &props)
            {
                self.thumb_bmp = Some(bmp);
            }
        }
    }

    pub fn render(&mut self, state: &IslandState, now: Instant) -> Result<()> {
        let thumb_img = state.media.thumbnail.as_ref();
        self.sync_thumbnail(state.media.thumbnail_id, thumb_img);

        let opacity = state.opacity.value.clamp(0.0, 1.0);
        let pill = state.current_pill_rect();
        let radius = state.radius.value.min(pill.width() * 0.5).min(pill.height() * 0.5);
        let view = state.current_view(now);

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));

            if opacity > 0.01 {
                // Soft layered shadow beneath the pill.
                self.draw_shadow(pill, radius, opacity);

                // Obsidian capsule fill.
                let body_rr = D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(pill),
                    radiusX: radius,
                    radiusY: radius,
                };
                let body_brush = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&hex(0x09090C, 0.96 * opacity), None)?;
                self.d2d_ctx.FillRoundedRectangle(&body_rr, &body_brush);

                // Hairline inner specular rim.
                let border_rect = Rect {
                    left: pill.left + 0.5,
                    top: pill.top + 0.5,
                    right: pill.right - 0.5,
                    bottom: pill.bottom - 0.5,
                };
                let border_rr = D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(border_rect),
                    radiusX: (radius - 0.5).max(1.0),
                    radiusY: (radius - 0.5).max(1.0),
                };
                let rim_brush = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.14 * opacity), None)?;
                self.d2d_ctx
                    .DrawRoundedRectangle(&border_rr, &rim_brush, 1.0, None);

                match view {
                    IslandView::IdleCompact => self.draw_idle_compact(state, pill, opacity)?,
                    IslandView::MediaCompact => self.draw_media_compact(state, pill, opacity)?,
                    IslandView::NotificationBanner => {
                        self.draw_notification_banner(state, pill, opacity)?
                    }
                    IslandView::ExpandedMedia => self.draw_expanded_media(state, pill, opacity)?,
                    IslandView::ExpandedNotification => {
                        self.draw_expanded_notification(state, pill, opacity)?
                    }
                    IslandView::ExpandedStatus => self.draw_expanded_status(state, pill, opacity)?,
                }
            }

            let _ = self.d2d_ctx.EndDraw(None, None);
            let _ = self.swap_chain.Present(1, DXGI_PRESENT(0));
            let _ = self.dcomp_device.Commit();
        }
        Ok(())
    }

    unsafe fn draw_shadow(&self, pill: Rect, radius: f32, opacity: f32) -> () {
        unsafe {
            for (spread, y_off, alpha) in [
                (10.0, 8.0, 0.11),
                (5.0, 4.0, 0.16),
                (2.0, 2.0, 0.22),
            ] {
                let srect = Rect::from_xywh(
                    pill.left - spread,
                    pill.top + y_off - spread * 0.4,
                    pill.width() + spread * 2.0,
                    pill.height() + spread * 1.4,
                );
                let srr = D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(srect),
                    radiusX: radius + spread,
                    radiusY: radius + spread,
                };
                if let Ok(brush) = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, alpha * opacity), None)
                {
                    self.d2d_ctx.FillRoundedRectangle(&srr, &brush);
                }
            }
        }
    }

    unsafe fn draw_idle_compact(&self, state: &IslandState, pill: Rect, opacity: f32) -> Result<()> {
        unsafe {
            let cy = (pill.top + pill.bottom) * 0.5;
            // Subtle sensor lens dot on the left.
            let lens_bg = self
                .d2d_ctx
                .CreateSolidColorBrush(&hex(0x161820, opacity), None)?;
            let lens_core = self
                .d2d_ctx
                .CreateSolidColorBrush(&hex(0x3B82F6, 0.55 * opacity), None)?;
            let lx = pill.left + 20.0;
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(lx - 5.0, cy - 5.0, 10.0, 10.0)),
                    radiusX: 5.0,
                    radiusY: 5.0,
                },
                &lens_bg,
            );
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(lx - 2.0, cy - 2.0, 4.0, 4.0)),
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &lens_core,
            );

            if !state.notifications.is_empty() {
                let badge = format!("{}", state.notifications.len());
                let accent = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&hex(0xFF453A, opacity), None)?;
                let white = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, opacity), None)?;
                let br = Rect::from_xywh(pill.right - 28.0, cy - 9.0, 18.0, 18.0);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(br),
                        radiusX: 9.0,
                        radiusY: 9.0,
                    },
                    &accent,
                );
                self.draw_text(&badge, &self.fmt_small_center, br, &white);

                let (time, _) = local_time_strings();
                let muted = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.85 * opacity), None)?;
                self.draw_text(
                    &time,
                    &self.fmt_small_center,
                    Rect::from_xywh(pill.left + 32.0, pill.top, pill.width() - 66.0, pill.height()),
                    &muted,
                );
            } else {
                let dot_color = if state.system.charging {
                    hex(0x30D158, 0.9 * opacity)
                } else {
                    rgba(1.0, 1.0, 1.0, 0.28 * opacity)
                };
                let dot_brush = self.d2d_ctx.CreateSolidColorBrush(&dot_color, None)?;
                let rx = pill.right - 18.0;
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(Rect::from_xywh(rx - 3.0, cy - 3.0, 6.0, 6.0)),
                        radiusX: 3.0,
                        radiusY: 3.0,
                    },
                    &dot_brush,
                );
            }
            Ok(())
        }
    }

    unsafe fn draw_media_compact(&self, state: &IslandState, pill: Rect, opacity: f32) -> Result<()> {
        unsafe {
            let cy = (pill.top + pill.bottom) * 0.5;
            let art_rect = Rect::from_xywh(pill.left + 10.0, cy - 11.0, 22.0, 22.0);
            self.draw_album_art(art_rect, 6.0, opacity)?;

            // Animated audio visualizer bars on the right.
            self.draw_equalizer(pill.right - 34.0, cy, state.eq_phase, state.media.playing, opacity)?;

            // Short title hint in the middle.
            if pill.width() > 160.0 {
                let title = truncate_chars(&state.media.title, 18);
                let brush = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.92 * opacity), None)?;
                self.draw_text(
                    &title,
                    &self.fmt_small,
                    Rect::from_xywh(art_rect.right + 10.0, pill.top, pill.width() - 86.0, pill.height()),
                    &brush,
                );
            }
            Ok(())
        }
    }

    unsafe fn draw_notification_banner(
        &self,
        state: &IslandState,
        pill: Rect,
        opacity: f32,
    ) -> Result<()> {
        unsafe {
            let Some(notif) = state.notifications.first() else {
                return Ok(());
            };
            let accent = self
                .d2d_ctx
                .CreateSolidColorBrush(&hex(0x0A84FF, opacity), None)?;
            let icon_rect = Rect::from_xywh(pill.left + 14.0, pill.top + 15.0, 32.0, 32.0);
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(icon_rect),
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                &accent,
            );
            let white = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, opacity), None)?;
            let muted = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.68 * opacity), None)?;
            self.draw_text("!", &self.fmt_icon, icon_rect, &white);

            let text_left = icon_rect.right + 12.0;
            let text_w = (pill.right - 20.0 - text_left).max(40.0);
            self.draw_text(
                &truncate_chars(&notif.title, 28),
                &self.fmt_title,
                Rect::from_xywh(text_left, pill.top + 12.0, text_w, 20.0),
                &white,
            );
            let sub = if notif.body.is_empty() {
                notif.app_name.as_str()
            } else {
                notif.body.as_str()
            };
            self.draw_text(
                &truncate_chars(sub, 36),
                &self.fmt_subtitle,
                Rect::from_xywh(text_left, pill.top + 32.0, text_w, 18.0),
                &muted,
            );
            Ok(())
        }
    }

    unsafe fn draw_expanded_media(&self, state: &IslandState, pill: Rect, opacity: f32) -> Result<()> {
        unsafe {
            let btns = expanded_buttons(pill);
            let art_rect = Rect::from_xywh(pill.left + 18.0, pill.top + 18.0, 52.0, 52.0);
            self.draw_album_art(art_rect, 12.0, opacity)?;

            let white = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, opacity), None)?;
            let muted = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.62 * opacity), None)?;

            let text_left = art_rect.right + 14.0;
            let text_w = (pill.right - 66.0 - text_left).max(60.0);
            self.draw_text(
                &truncate_chars(&state.media.title, 26),
                &self.fmt_title,
                Rect::from_xywh(text_left, pill.top + 21.0, text_w, 22.0),
                &white,
            );
            self.draw_text(
                &truncate_chars(&state.media.artist, 30),
                &self.fmt_subtitle,
                Rect::from_xywh(text_left, pill.top + 43.0, text_w, 18.0),
                &muted,
            );

            // Right equalizer or notification count pill.
            if !state.notifications.is_empty() {
                let badge_bg = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&hex(0xFF453A, 0.92 * opacity), None)?;
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(btns.tab),
                        radiusX: 11.0,
                        radiusY: 11.0,
                    },
                    &badge_bg,
                );
                self.draw_text(
                    &format!("{}", state.notifications.len()),
                    &self.fmt_small_center,
                    btns.tab,
                    &white,
                );
            } else {
                self.draw_equalizer(
                    pill.right - 42.0,
                    pill.top + 38.0,
                    state.eq_phase,
                    state.media.playing,
                    opacity,
                )?;
            }

            // Progress bar.
            let bar_rect = Rect::from_xywh(pill.left + 18.0, pill.top + 80.0, pill.width() - 36.0, 4.0);
            let track_bg = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.16 * opacity), None)?;
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(bar_rect),
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &track_bg,
            );
            if let Some(progress) = state.media.progress {
                let fill_w = (bar_rect.width() * progress.clamp(0.0, 1.0)).max(4.0);
                let fill_rect = Rect::from_xywh(bar_rect.left, bar_rect.top, fill_w, bar_rect.height());
                let fill_brush = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.88 * opacity), None)?;
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(fill_rect),
                        radiusX: 2.0,
                        radiusY: 2.0,
                    },
                    &fill_brush,
                );
            }

            // Transport buttons.
            let btn_bg = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.10 * opacity), None)?;
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(btns.play_pause),
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                &btn_bg,
            );
            self.draw_text("⏮", &self.fmt_icon, btns.prev, &muted);
            let pp_label = if state.media.playing { "⏸" } else { "▶" };
            self.draw_text(pp_label, &self.fmt_icon, btns.play_pause, &white);
            self.draw_text("⏭", &self.fmt_icon, btns.next, &muted);
            Ok(())
        }
    }

    unsafe fn draw_expanded_notification(
        &self,
        state: &IslandState,
        pill: Rect,
        opacity: f32,
    ) -> Result<()> {
        unsafe {
            let btns = expanded_buttons(pill);
            let Some(notif) = state.notifications.first() else {
                return self.draw_expanded_status(state, pill, opacity);
            };
            let white = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, opacity), None)?;
            let muted = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.65 * opacity), None)?;
            let accent = self
                .d2d_ctx
                .CreateSolidColorBrush(&hex(0x0A84FF, opacity), None)?;

            let header = if state.notifications.len() > 1 {
                format!("{}  ·  +{}", notif.app_name, state.notifications.len() - 1)
            } else {
                notif.app_name.clone()
            };
            self.draw_text(
                &truncate_chars(&header, 28),
                &self.fmt_small,
                Rect::from_xywh(pill.left + 20.0, pill.top + 14.0, pill.width() - 120.0, 22.0),
                &accent,
            );

            // Dismiss pill button.
            let dismiss_bg = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.12 * opacity), None)?;
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(btns.dismiss),
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                &dismiss_bg,
            );
            self.draw_text("Dismiss", &self.fmt_small_center, btns.dismiss, &white);

            // Title and body.
            self.draw_text(
                &truncate_chars(&notif.title, 36),
                &self.fmt_title,
                Rect::from_xywh(pill.left + 20.0, pill.top + 44.0, pill.width() - 40.0, 24.0),
                &white,
            );
            self.draw_text(
                &truncate_chars(&notif.body, 52),
                &self.fmt_subtitle,
                Rect::from_xywh(pill.left + 20.0, pill.top + 70.0, pill.width() - 40.0, 26.0),
                &muted,
            );
            Ok(())
        }
    }

    unsafe fn draw_expanded_status(&self, state: &IslandState, pill: Rect, opacity: f32) -> Result<()> {
        unsafe {
            let (time, date) = local_time_strings();
            let white = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, opacity), None)?;
            let muted = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.62 * opacity), None)?;
            let accent = self
                .d2d_ctx
                .CreateSolidColorBrush(&hex(0x30D158, opacity), None)?;
            let warn = self
                .d2d_ctx
                .CreateSolidColorBrush(&hex(0xFFD60A, 0.9 * opacity), None)?;

            self.draw_text(
                &time,
                &self.fmt_clock,
                Rect::from_xywh(pill.left + 22.0, pill.top + 16.0, 130.0, 32.0),
                &white,
            );
            self.draw_text(
                &date,
                &self.fmt_subtitle,
                Rect::from_xywh(pill.left + 22.0, pill.top + 48.0, 140.0, 18.0),
                &muted,
            );

            // Battery & volume summary on the right.
            let right_w = 150.0;
            let right_x = pill.right - right_w - 22.0;
            let bat_text = match state.system.battery_percent {
                Some(pct) if state.system.charging => format!("Charging · {pct}%"),
                Some(pct) => format!("Battery · {pct}%"),
                None => "AC Power".to_string(),
            };
            self.draw_text(
                &bat_text,
                &self.fmt_small_right,
                Rect::from_xywh(right_x, pill.top + 22.0, right_w, 18.0),
                if state.system.charging { &accent } else { &muted },
            );

            let vol_text = if state.system.muted {
                "Muted".to_string()
            } else {
                format!("Volume · {}%", state.system.volume_percent)
            };
            self.draw_text(
                &vol_text,
                &self.fmt_small_right,
                Rect::from_xywh(right_x, pill.top + 44.0, right_w, 18.0),
                &white,
            );

            // Divider line.
            let div_bg = self
                .d2d_ctx
                .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.08 * opacity), None)?;
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(
                        pill.left + 22.0,
                        pill.top + 74.0,
                        pill.width() - 44.0,
                        1.0,
                    )),
                    radiusX: 0.5,
                    radiusY: 0.5,
                },
                &div_bg,
            );

            // Notification status footer.
            let status_brush = match state.notif_status {
                crate::state::NotificationAccessStatus::Active => &accent,
                crate::state::NotificationAccessStatus::NeedsPackageIdentity
                | crate::state::NotificationAccessStatus::PermissionDenied => &warn,
                _ => &muted,
            };
            self.draw_text(
                state.notif_status.label(),
                &self.fmt_small,
                Rect::from_xywh(pill.left + 22.0, pill.top + 81.0, pill.width() - 44.0, 20.0),
                status_brush,
            );
            Ok(())
        }
    }

    unsafe fn draw_album_art(&self, rect: Rect, radius: f32, opacity: f32) -> Result<()> {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            if let Some(bmp) = &self.thumb_bmp {
                let d2d_rect = to_d2d_rect(rect);
                self.d2d_ctx.DrawBitmap(
                    bmp,
                    Some(&d2d_rect),
                    opacity,
                    windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
                let rim = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.14 * opacity), None)?;
                self.d2d_ctx.DrawRoundedRectangle(&rr, &rim, 0.8, None);
            } else {
                let bg = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&hex(0x27272A, opacity), None)?;
                self.d2d_ctx.FillRoundedRectangle(&rr, &bg);
                let fg = self
                    .d2d_ctx
                    .CreateSolidColorBrush(&hex(0xF472B6, opacity), None)?;
                self.draw_text("♪", &self.fmt_icon, rect, &fg);
            }
            Ok(())
        }
    }

    unsafe fn draw_equalizer(
        &self,
        left_x: f32,
        center_y: f32,
        phase: f32,
        playing: bool,
        opacity: f32,
    ) -> Result<()> {
        unsafe {
            let brush = self
                .d2d_ctx
                .CreateSolidColorBrush(&hex(0xF472B6, 0.92 * opacity), None)?;
            for i in 0..4 {
                let wave = if playing {
                    ((phase + i as f32 * 1.15).sin() * 0.5 + 0.5) * 0.78 + 0.22
                } else {
                    0.28
                };
                let h = 4.0 + wave * 12.0;
                let x = left_x + i as f32 * 5.5;
                let r = Rect::from_xywh(x, center_y - h * 0.5, 3.0, h);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(r),
                        radiusX: 1.5,
                        radiusY: 1.5,
                    },
                    &brush,
                );
            }
            Ok(())
        }
    }

    unsafe fn draw_text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        rect: Rect,
        brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    ) {
        if text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let d2d_rect = to_d2d_rect(rect);
        unsafe {
            self.d2d_ctx.DrawText(
                &wide,
                format,
                &d2d_rect,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

unsafe fn create_d3d_device() -> Result<ID3D11Device> {
    let mut device = None;
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let res = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    };
    if res.is_ok()
        && let Some(d) = device
    {
        return Ok(d);
    }

    // Fallback to WARP software rasterizer if hardware D3D11 is unavailable.
    let mut warp_device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            Default::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut warp_device),
            None,
            None,
        )?;
    }
    warp_device.ok_or_else(windows::core::Error::from_thread)
}

unsafe fn make_format(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let fmt = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("en-US"),
        )?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(fmt)
    }
}
