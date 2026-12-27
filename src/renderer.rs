//! Hardware-accelerated Direct3D 11 + DirectComposition + Direct2D + DirectWrite renderer.
//!
//! Uses a waitable flip-model swap chain for tear-free, monitor-VSync-paced animations,
//! a real GPU Gaussian shadow effect (`CLSID_D2D1Shadow`), grayscale text AA for crisp
//! premultiplied transparency, cached brushes, and rounded-rect layer clipping.

use std::collections::HashMap;
use std::time::Instant;

use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1Shadow, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_CREATION_PROPERTIES,
    D2D1_DEBUG_LEVEL_NONE, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_INT32, D2D1_PROPERTY_TYPE_VECTOR4,
    D2D1_ROUNDED_RECT, D2D1_SHADOW_OPTIMIZATION_QUALITY, D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION,
    D2D1_SHADOW_PROP_COLOR, D2D1_SHADOW_PROP_OPTIMIZATION, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1_THREADING_MODE_SINGLE_THREADED, D2D1CreateDevice, ID2D1Bitmap1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Effect, ID2D1Factory, ID2D1Geometry, ID2D1Image,
    ID2D1SolidColorBrush,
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
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
    IDXGISwapChain2,
};
use windows::core::{HSTRING, Interface, Result, w};

use crate::apps::{AppKind, AppProfile, NotificationPriority};
use crate::media::decode_image_bytes_to_pbgra;
use crate::spring::{CANVAS_H, CANVAS_W, Rect, expanded_buttons};
use crate::state::{
    BotMood, IslandState, IslandView, NotificationAccessStatus, RgbaImage, truncate_chars,
};
use crate::system::local_time_strings;
use crate::updater::UpdateState;

const ICON_WECHAT: &[u8] = include_bytes!("../assets/apps/wechat.png");
const ICON_QQ: &[u8] = include_bytes!("../assets/apps/qq.png");
const ICON_ORCA: &[u8] = include_bytes!("../assets/apps/orca.png");
const ICON_FEISHU: &[u8] = include_bytes!("../assets/apps/feishu.png");
const ICON_DINGTALK: &[u8] = include_bytes!("../assets/apps/dingtalk.png");
const ICON_TELEGRAM: &[u8] = include_bytes!("../assets/apps/telegram.png");
const ICON_DISCORD: &[u8] = include_bytes!("../assets/apps/discord.png");
const ICON_SLACK: &[u8] = include_bytes!("../assets/apps/slack.png");
const ICON_TEAMS: &[u8] = include_bytes!("../assets/apps/teams.png");
const ICON_CODEX: &[u8] = include_bytes!("../assets/apps/codex.png");
const ICON_VSCODE: &[u8] = include_bytes!("../assets/apps/vscode.png");
const ICON_BROWSER: &[u8] = include_bytes!("../assets/apps/browser.png");
const ICON_STEAM: &[u8] = include_bytes!("../assets/apps/steam.png");
const ICON_MAIL: &[u8] = include_bytes!("../assets/apps/mail.png");
const ICON_SYSTEM: &[u8] = include_bytes!("../assets/apps/system.png");

const SWAP_CHAIN_FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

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

struct Brushes {
    body: ID2D1SolidColorBrush,
    rim: ID2D1SolidColorBrush,
    white: ID2D1SolidColorBrush,
    muted: ID2D1SolidColorBrush,
    subtle: ID2D1SolidColorBrush,
    surface: ID2D1SolidColorBrush,
    accent_red: ID2D1SolidColorBrush,
    accent_green: ID2D1SolidColorBrush,
    accent_yellow: ID2D1SolidColorBrush,
    accent_pink: ID2D1SolidColorBrush,
    brand_dynamic: ID2D1SolidColorBrush,
    dark_ink: ID2D1SolidColorBrush,
    eye_glow: ID2D1SolidColorBrush,
    art_bg: ID2D1SolidColorBrush,
}

impl Brushes {
    unsafe fn new(ctx: &ID2D1DeviceContext) -> Result<Self> {
        unsafe {
            Ok(Self {
                body: ctx.CreateSolidColorBrush(&hex(0x09090C, 0.96), None)?,
                rim: ctx.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.11), None)?,
                white: ctx.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 1.0), None)?,
                muted: ctx.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.68), None)?,
                subtle: ctx.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.14), None)?,
                surface: ctx.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.12), None)?,
                accent_red: ctx.CreateSolidColorBrush(&hex(0xFF453A, 1.0), None)?,
                accent_green: ctx.CreateSolidColorBrush(&hex(0x30D158, 1.0), None)?,
                accent_yellow: ctx.CreateSolidColorBrush(&hex(0xFFD60A, 1.0), None)?,
                accent_pink: ctx.CreateSolidColorBrush(&hex(0xF472B6, 1.0), None)?,
                brand_dynamic: ctx.CreateSolidColorBrush(&hex(0x0A84FF, 1.0), None)?,
                dark_ink: ctx.CreateSolidColorBrush(&hex(0x0D1117, 1.0), None)?,
                eye_glow: ctx.CreateSolidColorBrush(&hex(0xD8F3FF, 0.24), None)?,
                art_bg: ctx.CreateSolidColorBrush(&hex(0x23242A, 1.0), None)?,
            })
        }
    }
}

pub struct Renderer {
    _d3d_device: ID3D11Device,
    _d2d_device: ID2D1Device,
    d2d_factory: ID2D1Factory,
    d2d_ctx: ID2D1DeviceContext,
    shadow_effect: Option<ID2D1Effect>,
    swap_chain: IDXGISwapChain1,
    frame_waitable: HANDLE,
    dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    _dwrite: IDWriteFactory,
    brushes: Brushes,

    fmt_title: IDWriteTextFormat,
    fmt_subtitle: IDWriteTextFormat,
    fmt_body_wrap: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_small_center: IDWriteTextFormat,
    fmt_small_right: IDWriteTextFormat,
    fmt_clock: IDWriteTextFormat,

    target_bmp: Option<ID2D1Bitmap1>,
    thumb_id: u64,
    thumb_bmp: Option<ID2D1Bitmap1>,
    builtin_icons: HashMap<AppKind, ID2D1Bitmap1>,
    dynamic_logos: HashMap<u64, ID2D1Bitmap1>,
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
                Flags: SWAP_CHAIN_FLAGS.0 as u32,
            };

            let swap_chain =
                dxgi_factory.CreateSwapChainForComposition(&d3d_device, &sc_desc, None)?;
            let swap_chain2: IDXGISwapChain2 = swap_chain.cast()?;
            let _ = swap_chain2.SetMaximumFrameLatency(1);
            let frame_waitable = swap_chain2.GetFrameLatencyWaitableObject();

            let d2d_props = D2D1_CREATION_PROPERTIES {
                threadingMode: D2D1_THREADING_MODE_SINGLE_THREADED,
                debugLevel: D2D1_DEBUG_LEVEL_NONE,
                options: D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
            };
            let d2d_device = D2D1CreateDevice(&dxgi_device, Some(&d2d_props))?;
            let d2d_factory = d2d_device.GetFactory()?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetDpi(dpi, dpi);
            // Critical for crisp premultiplied transparency (no ClearType color fringing / ghosting).
            d2d_ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let shadow_effect = d2d_ctx.CreateEffect(&CLSID_D2D1Shadow).ok().inspect(|fx| {
                let blur_sigma: f32 = 5.5;
                let _ = fx.SetValue(
                    D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    &blur_sigma.to_ne_bytes(),
                );
                let opt = D2D1_SHADOW_OPTIMIZATION_QUALITY.0;
                let _ = fx.SetValue(
                    D2D1_SHADOW_PROP_OPTIMIZATION.0 as u32,
                    D2D1_PROPERTY_TYPE_INT32,
                    &opt.to_ne_bytes(),
                );
            });

            let brushes = Brushes::new(&d2d_ctx)?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let fmt_title = make_format(&dwrite, 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_subtitle = make_format(&dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL)?;
            let fmt_body_wrap = make_format(&dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL)?;
            fmt_body_wrap.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            fmt_body_wrap.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            let fmt_small = make_format(&dwrite, 11.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            let fmt_small_center = make_format(&dwrite, 11.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            fmt_small_center.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let fmt_small_right = make_format(&dwrite, 11.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            fmt_small_right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            let fmt_clock = make_format(&dwrite, 22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;

            let builtin_icons = load_builtin_icons(&d2d_ctx);

            let mut renderer = Self {
                _d3d_device: d3d_device,
                _d2d_device: d2d_device,
                d2d_factory,
                d2d_ctx,
                shadow_effect,
                swap_chain,
                frame_waitable,
                dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                _dwrite: dwrite,
                brushes,
                fmt_title,
                fmt_subtitle,
                fmt_body_wrap,
                fmt_small,
                fmt_small_center,
                fmt_small_right,
                fmt_clock,
                target_bmp: None,
                thumb_id: 0,
                thumb_bmp: None,
                builtin_icons,
                dynamic_logos: HashMap::new(),
                dpi,
            };
            renderer.bind_target_bitmap()?;
            Ok(renderer)
        }
    }

    pub fn frame_waitable(&self) -> HANDLE {
        self.frame_waitable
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
                SWAP_CHAIN_FLAGS,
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
            let bmp = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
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
            let size = D2D_SIZE_U {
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

    fn cache_notif_logo(&mut self, logo_id: u64, img: Option<&RgbaImage>) {
        if logo_id == 0 || self.dynamic_logos.contains_key(&logo_id) {
            return;
        }
        if self.dynamic_logos.len() > 64 {
            self.dynamic_logos.clear();
        }
        if let Some(img) = img
            && let Some(bmp) = unsafe { create_d2d_bitmap(&self.d2d_ctx, img) }
        {
            self.dynamic_logos.insert(logo_id, bmp);
        }
    }

    pub fn render(&mut self, state: &IslandState, now: Instant) -> Result<()> {
        let thumb_img = state.media.thumbnail.as_ref();
        self.sync_thumbnail(state.media.thumbnail_id, thumb_img);
        if let Some(notif) = state.selected_notification() {
            self.cache_notif_logo(notif.logo_id, notif.app_logo.as_ref());
        }

        let opacity = state.opacity.value.clamp(0.0, 1.0);
        let pill = state.current_pill_rect();
        let radius = state
            .radius
            .value
            .min(pill.width() * 0.5)
            .min(pill.height() * 0.5);
        let view = state.current_view(now);
        let expand_t = state.expand_t.value.clamp(0.0, 1.0);

        // Compute smooth content fade so labels never abruptly pop mid-morph.
        let content_alpha = match view {
            IslandView::IdleCompact | IslandView::MediaCompact => {
                (1.0 - expand_t * 1.4).clamp(0.0, 1.0) * opacity
            }
            IslandView::NotificationBanner => opacity,
            IslandView::ExpandedMedia
            | IslandView::ExpandedNotification
            | IslandView::ExpandedStatus => ((expand_t - 0.18) / 0.65).clamp(0.0, 1.0) * opacity,
        };

        unsafe {
            let Some(target) = self.target_bmp.clone() else {
                return Ok(());
            };

            let body_rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(pill),
                radiusX: radius,
                radiusY: radius,
            };

            // Build the shadow command list BEFORE the main BeginDraw/EndDraw pass,
            // since Direct2D forbids switching render targets while inside BeginDraw.
            let shadow_cmd = if opacity > 0.01 && self.shadow_effect.is_some() {
                self.build_shadow_command_list(&body_rr)
            } else {
                None
            };

            self.d2d_ctx.SetTarget(&target);
            self.d2d_ctx.SetTransform(&Matrix3x2::identity());
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));

            if opacity > 0.01 {
                // Real GPU Gaussian blur shadow (smooth falloff, zero stepped ghost rings).
                if let Some(cmd_list) = &shadow_cmd {
                    self.draw_shadow_from_list(cmd_list, opacity);
                }

                // Crisp obsidian capsule fill.
                self.brushes.body.SetOpacity(opacity);
                self.d2d_ctx.FillRoundedRectangle(&body_rr, &self.brushes.body);

                // Clip inner content cleanly to the morphing rounded pill geometry.
                if content_alpha > 0.01
                    && let Ok(clip_geom) = self.d2d_factory.CreateRoundedRectangleGeometry(&body_rr)
                {
                    let mask: ID2D1Geometry = clip_geom.cast()?;
                    let params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: to_d2d_rect(pill),
                        geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    self.d2d_ctx.PushLayer(&params, None);

                    match view {
                        IslandView::IdleCompact => {
                            self.draw_idle_compact(state, pill, content_alpha)
                        }
                        IslandView::MediaCompact => {
                            self.draw_media_compact(state, pill, content_alpha)
                        }
                        IslandView::NotificationBanner => {
                            self.draw_notification_banner(state, pill, content_alpha)
                        }
                        IslandView::ExpandedMedia => {
                            self.draw_expanded_media(state, pill, content_alpha)
                        }
                        IslandView::ExpandedNotification => {
                            self.draw_expanded_notification(state, pill, content_alpha)
                        }
                        IslandView::ExpandedStatus => {
                            self.draw_expanded_status(state, pill, content_alpha)
                        }
                    }

                    self.d2d_ctx.PopLayer();
                    // Explicitly drop the ManuallyDrop mask reference to avoid leaking COM ref.
                    let mut mask_drop = params.geometricMask;
                    std::mem::ManuallyDrop::drop(&mut mask_drop);
                }

                // Restraint-first hairline rim: pure subtle specular or soft brand breathing tint.
                let border_rr = D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect {
                        left: pill.left + 0.5,
                        top: pill.top + 0.5,
                        right: pill.right - 0.5,
                        bottom: pill.bottom - 0.5,
                    }),
                    radiusX: (radius - 0.5).max(1.0),
                    radiusY: (radius - 0.5).max(1.0),
                };
                match view {
                    IslandView::IdleCompact => {
                        if let Some(notif) = state.selected_notification() {
                            // Pure circular silhouette — zero protruding badge! Only a faint breathing brand tint.
                            let breath = 0.24 + 0.14 * (state.float_phase.sin() * 0.5 + 0.5);
                            self.brushes
                                .brand_dynamic
                                .SetColor(&hex(notif.app.accent_rgb, 1.0));
                            self.brushes.brand_dynamic.SetOpacity(breath * opacity);
                            self.d2d_ctx.DrawRoundedRectangle(
                                &border_rr,
                                &self.brushes.brand_dynamic,
                                0.9,
                                None,
                            );
                        } else {
                            self.brushes.rim.SetOpacity(opacity);
                            self.d2d_ctx
                                .DrawRoundedRectangle(&border_rr, &self.brushes.rim, 0.85, None);
                        }
                    }
                    IslandView::NotificationBanner | IslandView::ExpandedNotification => {
                        if let Some(notif) = state.selected_notification() {
                            let rim_alpha = if notif.priority == NotificationPriority::High {
                                0.26 + 0.22 * (state.pulse_phase.sin() * 0.5 + 0.5)
                            } else {
                                0.18
                            };
                            self.brushes.rim.SetOpacity(0.75 * opacity);
                            self.d2d_ctx
                                .DrawRoundedRectangle(&border_rr, &self.brushes.rim, 0.8, None);
                            self.brushes
                                .brand_dynamic
                                .SetColor(&hex(notif.app.accent_rgb, 1.0));
                            self.brushes.brand_dynamic.SetOpacity(rim_alpha * opacity);
                            self.d2d_ctx.DrawRoundedRectangle(
                                &border_rr,
                                &self.brushes.brand_dynamic,
                                0.95,
                                None,
                            );
                        } else {
                            self.brushes.rim.SetOpacity(opacity);
                            self.d2d_ctx
                                .DrawRoundedRectangle(&border_rr, &self.brushes.rim, 0.85, None);
                        }
                    }
                    _ => {
                        self.brushes.rim.SetOpacity(opacity);
                        self.d2d_ctx
                            .DrawRoundedRectangle(&border_rr, &self.brushes.rim, 0.85, None);
                    }
                }
            }

            let _ = self.d2d_ctx.EndDraw(None, None);
            let _ = self.swap_chain.Present(1, DXGI_PRESENT(0));
            let _ = self.dcomp_device.Commit();
        }
        Ok(())
    }

    unsafe fn build_shadow_command_list(
        &self,
        body_rr: &D2D1_ROUNDED_RECT,
    ) -> Option<windows::Win32::Graphics::Direct2D::ID2D1CommandList> {
        unsafe {
            let cmd_list = self.d2d_ctx.CreateCommandList().ok()?;
            self.d2d_ctx.SetTarget(&cmd_list);
            self.d2d_ctx.SetTransform(&Matrix3x2::identity());
            self.d2d_ctx.BeginDraw();
            self.brushes.body.SetOpacity(1.0);
            self.d2d_ctx.FillRoundedRectangle(body_rr, &self.brushes.body);
            let _ = self.d2d_ctx.EndDraw(None, None);
            cmd_list.Close().ok()?;
            Some(cmd_list)
        }
    }

    unsafe fn draw_shadow_from_list(
        &self,
        cmd_list: &windows::Win32::Graphics::Direct2D::ID2D1CommandList,
        opacity: f32,
    ) {
        let Some(shadow_fx) = &self.shadow_effect else {
            return;
        };
        unsafe {
            let shadow_color: [f32; 4] = [0.0, 0.0, 0.0, 0.28 * opacity];
            let color_bytes = std::slice::from_raw_parts(
                shadow_color.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&shadow_color),
            );
            let _ = shadow_fx.SetValue(
                D2D1_SHADOW_PROP_COLOR.0 as u32,
                D2D1_PROPERTY_TYPE_VECTOR4,
                color_bytes,
            );

            if let Ok(input_img) = cmd_list.cast::<ID2D1Image>() {
                shadow_fx.SetInput(0, Some(&input_img), true);
                if let Ok(out_img) = shadow_fx.GetOutput() {
                    let offset = Vector2 { x: 0.0, y: 3.0 };
                    self.d2d_ctx.DrawImage(
                        &out_img,
                        Some(&offset),
                        None,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    );
                }
                shadow_fx.SetInput(0, None, true);
            }
        }
    }

    /// Draws the minimalist flat round Grok Bot face inside the orb/compact pill.
    unsafe fn draw_grok_bot_face(
        &self,
        cx: f32,
        cy: f32,
        eye_scale_y: f32,
        gaze_x: f32,
        gaze_y: f32,
        eye_rgb: u32,
        halo_rgb: u32,
        opacity: f32,
        happy: bool,
    ) {
        unsafe {
            let eye_w: f32 = 6.2;
            let eye_h = (9.2 * eye_scale_y).max(1.8);
            let eye_r = (eye_w * 0.5).min(eye_h * 0.5);
            let spacing = 7.4;

            self.brushes.brand_dynamic.SetColor(&hex(eye_rgb, 1.0));
            self.brushes.eye_glow.SetColor(&hex(halo_rgb, 0.28));
            self.brushes.brand_dynamic.SetOpacity(opacity);
            self.brushes.eye_glow.SetOpacity(opacity);

            for dir in [-1.0f32, 1.0f32] {
                let ex = cx + dir * spacing + gaze_x.clamp(-4.8, 4.8);
                let ey = cy + gaze_y.clamp(-3.5, 3.5) + if happy { -0.6 } else { 0.0 };

                let halo = Rect::from_xywh(
                    ex - eye_w * 0.5 - 2.2,
                    ey - eye_h * 0.5 - 2.2,
                    eye_w + 4.4,
                    eye_h + 4.4,
                );
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(halo),
                        radiusX: eye_r + 2.2,
                        radiusY: eye_r + 2.2,
                    },
                    &self.brushes.eye_glow,
                );

                let eye = Rect::from_xywh(ex - eye_w * 0.5, ey - eye_h * 0.5, eye_w, eye_h);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(eye),
                        radiusX: eye_r,
                        radiusY: eye_r,
                    },
                    &self.brushes.brand_dynamic,
                );
            }
        }
    }

    unsafe fn draw_idle_compact(&self, state: &IslandState, pill: Rect, opacity: f32) {
        unsafe {
            let cx = (pill.left + pill.right) * 0.5;
            let cy = (pill.top + pill.bottom) * 0.5;
            let combined_eye_y = state.eye_scale_y * state.eye_widen.value;
            let breath = 0.5 + 0.5 * state.float_phase.sin();
            if let Some(notif) = state.selected_notification() {
                // Pure circular orb: calm eyes shifted gently upward + delicate breathing brand light dot inside the bottom rim.
                self.draw_grok_bot_face(
                    cx,
                    cy - 2.0,
                    combined_eye_y,
                    state.gaze_x.value,
                    state.gaze_y.value,
                    0xF1F5F9,
                    notif.app.accent_rgb,
                    opacity * (0.94 + 0.06 * breath),
                    false,
                );

                // Minimalist breathing indicator dot nestled inside bottom of the orb (zero cluttered number bubble!).
                let dot_y = pill.bottom - 7.5;
                let dot_r = 2.2 + 0.45 * breath;
                let halo_r = dot_r + 2.6;
                self.brushes
                    .eye_glow
                    .SetColor(&hex(notif.app.accent_rgb, 0.28 + 0.18 * breath));
                self.brushes.eye_glow.SetOpacity(opacity);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(Rect::from_xywh(
                            cx - halo_r,
                            dot_y - halo_r,
                            halo_r * 2.0,
                            halo_r * 2.0,
                        )),
                        radiusX: halo_r,
                        radiusY: halo_r,
                    },
                    &self.brushes.eye_glow,
                );
                self.brushes
                    .brand_dynamic
                    .SetColor(&hex(notif.app.accent_rgb, 1.0));
                self.brushes
                    .brand_dynamic
                    .SetOpacity((0.82 + 0.18 * breath) * opacity);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(Rect::from_xywh(
                            cx - dot_r,
                            dot_y - dot_r,
                            dot_r * 2.0,
                            dot_r * 2.0,
                        )),
                        radiusX: dot_r,
                        radiusY: dot_r,
                    },
                    &self.brushes.brand_dynamic,
                );
            } else {
                // Pure floating flat round Grok Bot orb!
                let eye_tint = match state.mood {
                    BotMood::Sleepy => 0x94A3B8,
                    BotMood::Calm if state.system.charging => 0x6EE7B7,
                    BotMood::Calm => 0xE8F4FF,
                };
                self.draw_grok_bot_face(
                    cx,
                    cy,
                    combined_eye_y,
                    state.gaze_x.value,
                    state.gaze_y.value,
                    eye_tint,
                    eye_tint,
                    opacity * (0.92 + 0.08 * breath),
                    state.system.charging,
                );
            }
        }
    }

    unsafe fn draw_media_compact(&self, state: &IslandState, pill: Rect, opacity: f32) {
        unsafe {
            let cy = (pill.top + pill.bottom) * 0.5;
            let art_rect = Rect::from_xywh(pill.left + 10.0, cy - 11.0, 22.0, 22.0);
            self.draw_album_art(art_rect, 6.0, opacity);

            self.draw_equalizer(
                pill.right - 34.0,
                cy,
                state.eq_phase,
                state.media.playing,
                opacity,
            );

            if pill.width() > 160.0 {
                let title = truncate_chars(&state.media.title, 12);
                self.brushes.white.SetOpacity(0.92 * opacity);
                self.draw_text(
                    &title,
                    &self.fmt_small,
                    Rect::from_xywh(
                        art_rect.right + 10.0,
                        pill.top,
                        pill.width() - 86.0,
                        pill.height(),
                    ),
                    &self.brushes.white,
                );
            }
        }
    }

    /// Scheme A: Apple-style ultra-slim streamlined capsule notification banner.
    /// Zero boxy tag chips, zero protruding number balls, zero outer wireframe lines.
    unsafe fn draw_notification_banner(&self, state: &IslandState, pill: Rect, opacity: f32) {
        unsafe {
            let Some(notif) = state.selected_notification() else {
                return;
            };
            let cy = (pill.top + pill.bottom) * 0.5;
            let icon_size = 30.0;
            let icon_rect = Rect::from_xywh(
                pill.left + 11.0,
                cy - icon_size * 0.5,
                icon_size,
                icon_size,
            );
            self.draw_app_badge(&notif.app, notif.logo_id, icon_rect, opacity);

            self.brushes.white.SetOpacity(0.96 * opacity);
            self.brushes.muted.SetOpacity(0.66 * opacity);

            let text_left = icon_rect.right + 11.0;
            let right_pad = if state.notifications.len() > 1 { 26.0 } else { 18.0 };
            let text_w = (pill.right - right_pad - text_left).max(60.0);

            // Clean title on left + subtle timestamp on right.
            let time_w = 40.0;
            self.draw_text(
                &truncate_chars(&notif.title, 18),
                &self.fmt_title,
                Rect::from_xywh(text_left, pill.top + 7.5, (text_w - time_w).max(40.0), 18.0),
                &self.brushes.white,
            );
            self.brushes.muted.SetOpacity(0.45 * opacity);
            self.draw_text(
                &notif.time_label,
                &self.fmt_small_right,
                Rect::from_xywh(text_left + text_w - time_w, pill.top + 8.0, time_w, 16.0),
                &self.brushes.muted,
            );

            // Subtle compact preview line beneath title.
            self.brushes.muted.SetOpacity(0.66 * opacity);
            let sub = if notif.body.is_empty() {
                notif.app.display_name.clone()
            } else {
                notif.body.clone()
            };
            self.draw_text(
                &truncate_chars(&sub, 26),
                &self.fmt_subtitle,
                Rect::from_xywh(text_left, pill.top + 25.5, text_w, 17.0),
                &self.brushes.muted,
            );

            // If multiple notifications are queued, show only a tiny refined breathing dot on the far right.
            if state.notifications.len() > 1 {
                let dot_x = pill.right - 14.0;
                let dot_r = 2.6;
                self.brushes
                    .brand_dynamic
                    .SetColor(&hex(notif.app.accent_rgb, 1.0));
                self.brushes.brand_dynamic.SetOpacity(0.9 * opacity);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(Rect::from_xywh(
                            dot_x - dot_r,
                            cy - dot_r,
                            dot_r * 2.0,
                            dot_r * 2.0,
                        )),
                        radiusX: dot_r,
                        radiusY: dot_r,
                    },
                    &self.brushes.brand_dynamic,
                );
            }
        }
    }

    unsafe fn draw_expanded_media(&self, state: &IslandState, pill: Rect, opacity: f32) {
        unsafe {
            let btns = expanded_buttons(pill);
            let art_rect = Rect::from_xywh(pill.left + 18.0, pill.top + 18.0, 52.0, 52.0);
            self.draw_album_art(art_rect, 12.0, opacity);

            self.brushes.white.SetOpacity(opacity);
            self.brushes.muted.SetOpacity(opacity);
            self.brushes.subtle.SetOpacity(opacity);
            self.brushes.surface.SetOpacity(opacity);

            let text_left = art_rect.right + 14.0;
            let text_w = (pill.right - 66.0 - text_left).max(60.0);
            self.draw_text(
                &truncate_chars(&state.media.title, 16),
                &self.fmt_title,
                Rect::from_xywh(text_left, pill.top + 21.0, text_w, 22.0),
                &self.brushes.white,
            );
            self.draw_text(
                &truncate_chars(&state.media.artist, 20),
                &self.fmt_subtitle,
                Rect::from_xywh(text_left, pill.top + 43.0, text_w, 18.0),
                &self.brushes.muted,
            );

            if !state.notifications.is_empty() {
                self.brushes.accent_red.SetOpacity(0.95 * opacity);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(btns.tab),
                        radiusX: 11.0,
                        radiusY: 11.0,
                    },
                    &self.brushes.accent_red,
                );
                self.draw_text(
                    &format!("{}", state.notifications.len()),
                    &self.fmt_small_center,
                    btns.tab,
                    &self.brushes.white,
                );
            } else {
                self.draw_equalizer(
                    pill.right - 42.0,
                    pill.top + 38.0,
                    state.eq_phase,
                    state.media.playing,
                    opacity,
                );
            }

            // Progress track.
            let bar_rect =
                Rect::from_xywh(pill.left + 18.0, pill.top + 80.0, pill.width() - 36.0, 4.0);
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(bar_rect),
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &self.brushes.subtle,
            );
            if let Some(progress) = state.media.progress {
                let fill_w = (bar_rect.width() * progress.clamp(0.0, 1.0)).max(4.0);
                let fill_rect =
                    Rect::from_xywh(bar_rect.left, bar_rect.top, fill_w, bar_rect.height());
                self.brushes.white.SetOpacity(0.9 * opacity);
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(fill_rect),
                        radiusX: 2.0,
                        radiusY: 2.0,
                    },
                    &self.brushes.white,
                );
            }

            // Crisp vector transport buttons.
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(btns.play_pause),
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                &self.brushes.surface,
            );
            self.brushes.white.SetOpacity(opacity);
            self.brushes.muted.SetOpacity(opacity);
            self.draw_skip_icon(btns.prev, false, &self.brushes.muted);
            if state.media.playing {
                self.draw_pause_icon(btns.play_pause, &self.brushes.white);
            } else {
                self.draw_play_icon(btns.play_pause, &self.brushes.white);
            }
            self.draw_skip_icon(btns.next, true, &self.brushes.muted);
        }
    }

    /// Scheme A: Minimalist frameless expanded notification card with subtle vector controls & iOS page dots.
    unsafe fn draw_expanded_notification(&self, state: &IslandState, pill: Rect, opacity: f32) {
        unsafe {
            let btns = expanded_buttons(pill);
            let Some(notif) = state.selected_notification() else {
                self.draw_expanded_status(state, pill, opacity);
                return;
            };
            self.brushes.white.SetOpacity(0.96 * opacity);
            self.brushes.muted.SetOpacity(0.62 * opacity);
            self.brushes.subtle.SetOpacity(0.45 * opacity);
            self.brushes
                .brand_dynamic
                .SetColor(&hex(notif.app.accent_rgb, 1.0));
            self.brushes.brand_dynamic.SetOpacity(0.9 * opacity);

            let total = state.notifications.len();
            let header = match &notif.tag {
                Some(tag) => format!("{} · {} · {}", notif.app.display_name, tag, notif.time_label),
                None => format!("{} · {}", notif.app.display_name, notif.time_label),
            };
            let header_w = if total > 1 {
                pill.width() - 108.0
            } else {
                pill.width() - 78.0
            };

            // Quiet brand micro-dot + app name header.
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(pill.left + 18.0, pill.top + 20.5, 5.0, 5.0)),
                    radiusX: 2.5,
                    radiusY: 2.5,
                },
                &self.brushes.brand_dynamic,
            );
            self.brushes.muted.SetOpacity(0.58 * opacity);
            self.draw_text(
                &truncate_chars(&header, 24),
                &self.fmt_small,
                Rect::from_xywh(pill.left + 28.0, pill.top + 12.0, header_w, 22.0),
                &self.brushes.muted,
            );

            // Frameless minimalist top-right icon buttons (double-check clear-all + crisp X dismiss).
            self.brushes.muted.SetOpacity(0.55 * opacity);
            if total > 1 {
                self.draw_clear_all_icon(btns.clear_all, &self.brushes.muted);
            }
            self.draw_close_icon(btns.dismiss, &self.brushes.muted);

            // Clean icon + spacious typography.
            let badge_rect = Rect::from_xywh(pill.left + 18.0, pill.top + 41.0, 38.0, 38.0);
            self.draw_app_badge(&notif.app, notif.logo_id, badge_rect, opacity);

            let text_left = badge_rect.right + 12.0;
            let text_w = (pill.right - 20.0 - text_left).max(80.0);
            self.draw_text(
                &truncate_chars(&notif.title, 22),
                &self.fmt_title,
                Rect::from_xywh(text_left, pill.top + 39.0, text_w, 21.0),
                &self.brushes.white,
            );
            self.brushes.muted.SetOpacity(0.68 * opacity);
            self.draw_text(
                &truncate_chars(&notif.body, 54),
                &self.fmt_body_wrap,
                Rect::from_xywh(text_left, pill.top + 61.0, text_w, 34.0),
                &self.brushes.muted,
            );

            // Minimal iOS-style page dots + subtle chevrons when multiple messages exist.
            if total > 1 {
                let idx = state.selected_notif_index.min(total - 1);
                let prev_brush = if idx > 0 {
                    self.brushes.muted.SetOpacity(0.75 * opacity);
                    &self.brushes.muted
                } else {
                    self.brushes.subtle.SetOpacity(0.35 * opacity);
                    &self.brushes.subtle
                };
                self.draw_chevron_icon(btns.notif_prev, false, prev_brush);

                let next_brush = if idx + 1 < total {
                    self.brushes.muted.SetOpacity(0.75 * opacity);
                    &self.brushes.muted
                } else {
                    self.brushes.subtle.SetOpacity(0.35 * opacity);
                    &self.brushes.subtle
                };
                self.draw_chevron_icon(btns.notif_next, true, next_brush);

                // Draw up to 5 sleek dots centered between the chevrons.
                let visible_dots = total.min(5);
                let active_dot = if total <= 5 {
                    idx
                } else {
                    (idx * 4) / (total - 1)
                };
                let cx = (pill.left + pill.right) * 0.5;
                let dy = pill.bottom - 18.0;
                let spacing = 9.0;
                let start_x = cx - ((visible_dots - 1) as f32 * spacing) * 0.5;
                for d in 0..visible_dots {
                    let dx = start_x + d as f32 * spacing;
                    let is_active = d == active_dot;
                    let r = if is_active { 2.6 } else { 2.0 };
                    let brush = if is_active {
                        self.brushes.white.SetOpacity(0.92 * opacity);
                        &self.brushes.white
                    } else {
                        self.brushes.subtle.SetOpacity(0.55 * opacity);
                        &self.brushes.subtle
                    };
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(dx - r, dy - r, r * 2.0, r * 2.0)),
                            radiusX: r,
                            radiusY: r,
                        },
                        brush,
                    );
                }
            }
        }
    }

    unsafe fn draw_expanded_status(&self, state: &IslandState, pill: Rect, opacity: f32) {
        unsafe {
            let (time, date) = local_time_strings();
            self.brushes.white.SetOpacity(opacity);
            self.brushes.muted.SetOpacity(opacity);
            self.brushes.accent_green.SetOpacity(opacity);
            self.brushes.accent_yellow.SetOpacity(0.95 * opacity);
            self.brushes.subtle.SetOpacity(0.65 * opacity);

            self.draw_text(
                &time,
                &self.fmt_clock,
                Rect::from_xywh(pill.left + 22.0, pill.top + 16.0, 130.0, 32.0),
                &self.brushes.white,
            );
            self.draw_text(
                &date,
                &self.fmt_subtitle,
                Rect::from_xywh(pill.left + 22.0, pill.top + 48.0, 140.0, 18.0),
                &self.brushes.muted,
            );

            let right_w = 150.0;
            let right_x = pill.right - right_w - 22.0;
            let bat_text = match state.system.battery_percent {
                Some(pct) if state.system.charging => format!("充电中 · {pct}%"),
                Some(pct) => format!("电量 · {pct}%"),
                None => "电源直连".to_string(),
            };
            self.draw_text(
                &bat_text,
                &self.fmt_small_right,
                Rect::from_xywh(right_x, pill.top + 22.0, right_w, 18.0),
                if state.system.charging {
                    &self.brushes.accent_green
                } else {
                    &self.brushes.muted
                },
            );

            let vol_text = if state.system.muted {
                "已静音".to_string()
            } else {
                format!("音量 · {}%", state.system.volume_percent)
            };
            self.draw_text(
                &vol_text,
                &self.fmt_small_right,
                Rect::from_xywh(right_x, pill.top + 44.0, right_w, 18.0),
                &self.brushes.white,
            );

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
                &self.brushes.subtle,
            );

            let (footer_text, footer_brush): (String, &ID2D1SolidColorBrush) =
                match &state.update_state {
                    UpdateState::Available(info) => {
                        self.brushes.brand_dynamic.SetColor(&hex(0x38BDF8, 1.0));
                        self.brushes.brand_dynamic.SetOpacity(opacity);
                        (
                            format!("发现新版本 {} · 点击立即更新", info.version),
                            &self.brushes.brand_dynamic,
                        )
                    }
                    UpdateState::Downloading(ver) => {
                        self.brushes.brand_dynamic.SetColor(&hex(0x38BDF8, 1.0));
                        self.brushes.brand_dynamic.SetOpacity(opacity);
                        (format!("正在下载更新 {ver}…"), &self.brushes.brand_dynamic)
                    }
                    UpdateState::Checking => ("正在检查更新…".to_string(), &self.brushes.muted),
                    UpdateState::UpToDate => (
                        format!("暂无新消息 · 已是最新 v{}", crate::updater::CURRENT_VERSION),
                        &self.brushes.accent_green,
                    ),
                    UpdateState::Failed(err) => {
                        (format!("检查更新失败：{err}"), &self.brushes.accent_yellow)
                    }
                    UpdateState::Idle => {
                        if state.notif_status == NotificationAccessStatus::Active {
                            ("暂无新消息 · 通知监听中".to_string(), &self.brushes.accent_green)
                        } else {
                            let status_brush = match state.notif_status {
                                NotificationAccessStatus::NeedsPackageIdentity
                                | NotificationAccessStatus::PermissionDenied => {
                                    &self.brushes.accent_yellow
                                }
                                _ => &self.brushes.muted,
                            };
                            (
                                format!("暂无新消息 · {}", state.notif_status.label()),
                                status_brush,
                            )
                        }
                    }
                };
            self.draw_text(
                &footer_text,
                &self.fmt_small,
                Rect::from_xywh(pill.left + 22.0, pill.top + 81.0, pill.width() - 44.0, 20.0),
                footer_brush,
            );
        }
    }

    unsafe fn draw_album_art(&self, rect: Rect, radius: f32, opacity: f32) {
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
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
                self.brushes.rim.SetOpacity(opacity);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.brushes.rim, 0.75, None);
            } else {
                self.brushes.art_bg.SetOpacity(opacity);
                self.brushes.accent_pink.SetOpacity(opacity);
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.brushes.art_bg);
                self.draw_music_icon(
                    (rect.left + rect.right) * 0.5,
                    (rect.top + rect.bottom) * 0.5,
                    rect.width().min(rect.height()) * 0.24,
                    &self.brushes.accent_pink,
                );
            }
        }
    }

    unsafe fn draw_equalizer(
        &self,
        left_x: f32,
        center_y: f32,
        phase: f32,
        playing: bool,
        opacity: f32,
    ) {
        unsafe {
            self.brushes.accent_pink.SetOpacity(0.95 * opacity);
            for i in 0..4 {
                let wave = if playing {
                    ((phase + i as f32 * 1.15).sin() * 0.5 + 0.5) * 0.78 + 0.22
                } else {
                    0.26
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
                    &self.brushes.accent_pink,
                );
            }
        }
    }

    unsafe fn draw_play_icon(&self, rect: Rect, brush: &ID2D1SolidColorBrush) {
        let cx = (rect.left + rect.right) * 0.5 + 1.0;
        let cy = (rect.top + rect.bottom) * 0.5;
        let s = 6.0;
        unsafe {
            let Ok(path) = self.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else {
                return;
            };
            sink.BeginFigure(
                Vector2 { x: cx - s * 0.75, y: cy - s },
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(Vector2 { x: cx + s * 0.95, y: cy });
            sink.AddLine(Vector2 { x: cx - s * 0.75, y: cy + s });
            sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.d2d_ctx.FillGeometry(&path, brush, None);
            }
        }
    }

    unsafe fn draw_pause_icon(&self, rect: Rect, brush: &ID2D1SolidColorBrush) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        unsafe {
            for dx in [-3.5f32, 3.5f32] {
                self.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: to_d2d_rect(Rect::from_xywh(cx + dx - 1.5, cy - 5.5, 3.0, 11.0)),
                        radiusX: 1.2,
                        radiusY: 1.2,
                    },
                    brush,
                );
            }
        }
    }

    unsafe fn draw_skip_icon(&self, rect: Rect, forward: bool, brush: &ID2D1SolidColorBrush) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let dir = if forward { 1.0 } else { -1.0 };
        let s = 4.8;
        unsafe {
            // Vertical bar.
            let bar_x = cx + dir * 4.2;
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(bar_x - 1.0, cy - s, 2.0, s * 2.0)),
                    radiusX: 1.0,
                    radiusY: 1.0,
                },
                brush,
            );
            // Triangle pointing toward the bar.
            let Ok(path) = self.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else {
                return;
            };
            sink.BeginFigure(
                Vector2 { x: cx - dir * 4.8, y: cy - s },
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(Vector2 { x: cx + dir * 3.0, y: cy });
            sink.AddLine(Vector2 { x: cx - dir * 4.8, y: cy + s });
            sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.d2d_ctx.FillGeometry(&path, brush, None);
            }
        }
    }

    unsafe fn draw_music_icon(&self, cx: f32, cy: f32, s: f32, brush: &ID2D1SolidColorBrush) {
        unsafe {
            // Simple crisp note head + stem + flag.
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(cx - s * 0.75, cy + s * 0.1, s * 1.1, s * 0.8)),
                    radiusX: s * 0.4,
                    radiusY: s * 0.4,
                },
                brush,
            );
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(cx + s * 0.15, cy - s * 0.9, s * 0.25, s * 1.45)),
                    radiusX: 1.0,
                    radiusY: 1.0,
                },
                brush,
            );
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(cx + s * 0.15, cy - s * 0.9, s * 0.75, s * 0.3)),
                    radiusX: 1.0,
                    radiusY: 1.0,
                },
                brush,
            );
        }
    }

    unsafe fn draw_close_icon(&self, rect: Rect, brush: &ID2D1SolidColorBrush) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let d = 3.6;
        unsafe {
            self.d2d_ctx.DrawLine(
                Vector2 { x: cx - d, y: cy - d },
                Vector2 { x: cx + d, y: cy + d },
                brush,
                1.5,
                None,
            );
            self.d2d_ctx.DrawLine(
                Vector2 { x: cx + d, y: cy - d },
                Vector2 { x: cx - d, y: cy + d },
                brush,
                1.5,
                None,
            );
        }
    }

    unsafe fn draw_clear_all_icon(&self, rect: Rect, brush: &ID2D1SolidColorBrush) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        // Minimal double-check mark icon (clear all read).
        unsafe {
            for offset in [-2.4f32, 2.0f32] {
                let x0 = cx + offset - 3.0;
                let y0 = cy + 0.2;
                let xm = cx + offset - 0.8;
                let ym = cy + 2.8;
                let x1 = cx + offset + 3.4;
                let y1 = cy - 2.6;
                self.d2d_ctx
                    .DrawLine(Vector2 { x: x0, y: y0 }, Vector2 { x: xm, y: ym }, brush, 1.4, None);
                self.d2d_ctx
                    .DrawLine(Vector2 { x: xm, y: ym }, Vector2 { x: x1, y: y1 }, brush, 1.4, None);
            }
        }
    }

    unsafe fn draw_chevron_icon(&self, rect: Rect, right: bool, brush: &ID2D1SolidColorBrush) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let dir = if right { 1.0 } else { -1.0 };
        let p1 = Vector2 { x: cx - dir * 2.2, y: cy - 4.2 };
        let p2 = Vector2 { x: cx + dir * 2.4, y: cy };
        let p3 = Vector2 { x: cx - dir * 2.2, y: cy + 4.2 };
        unsafe {
            self.d2d_ctx.DrawLine(p1, p2, brush, 1.8, None);
            self.d2d_ctx.DrawLine(p2, p3, brush, 1.8, None);
        }
    }

    unsafe fn draw_app_badge(&self, app: &AppProfile, logo_id: u64, rect: Rect, opacity: f32) {
        unsafe {
            let bmp = self
                .builtin_icons
                .get(&app.kind)
                .or_else(|| (logo_id != 0).then(|| self.dynamic_logos.get(&logo_id)).flatten());
            if let Some(bmp) = bmp {
                let d2d_rect = to_d2d_rect(rect);
                self.d2d_ctx.DrawBitmap(
                    bmp,
                    Some(&d2d_rect),
                    opacity,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
                return;
            }
            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let s = rect.width().min(rect.height());
            let r = s * 0.28;
            let bg_rgb = match app.kind {
                AppKind::Orca => 0x0F172A,
                _ => app.accent_rgb,
            };
            self.brushes.brand_dynamic.SetColor(&hex(bg_rgb, 1.0));
            self.brushes.brand_dynamic.SetOpacity(opacity);
            self.brushes.white.SetOpacity(opacity);
            self.brushes.dark_ink.SetOpacity(opacity);

            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(rect),
                    radiusX: r,
                    radiusY: r,
                },
                &self.brushes.brand_dynamic,
            );

            match app.kind {
                AppKind::WeChat => {
                    // Dual cute chat bubbles representing WeChat.
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.30,
                                cy - s * 0.22,
                                s * 0.40,
                                s * 0.31,
                            )),
                            radiusX: s * 0.14,
                            radiusY: s * 0.14,
                        },
                        &self.brushes.white,
                    );
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.04,
                                cy - s * 0.02,
                                s * 0.34,
                                s * 0.25,
                            )),
                            radiusX: s * 0.11,
                            radiusY: s * 0.11,
                        },
                        &self.brushes.white,
                    );
                    self.brushes.brand_dynamic.SetColor(&hex(0x07C160, 1.0));
                    for dx in [-s * 0.16, -s * 0.04] {
                        self.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: to_d2d_rect(Rect::from_xywh(
                                    cx + dx - 1.3,
                                    cy - s * 0.09,
                                    2.6,
                                    2.6,
                                )),
                                radiusX: 1.3,
                                radiusY: 1.3,
                            },
                            &self.brushes.brand_dynamic,
                        );
                    }
                }
                AppKind::QQ => {
                    // Crisp stylized QQ penguin silhouette.
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.20,
                                cy - s * 0.28,
                                s * 0.40,
                                s * 0.50,
                            )),
                            radiusX: s * 0.20,
                            radiusY: s * 0.20,
                        },
                        &self.brushes.white,
                    );
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.14,
                                cy - s * 0.10,
                                s * 0.28,
                                s * 0.26,
                            )),
                            radiusX: s * 0.13,
                            radiusY: s * 0.13,
                        },
                        &self.brushes.dark_ink,
                    );
                    // Signature red scarf accent.
                    self.brushes.accent_red.SetOpacity(opacity);
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.21,
                                cy - s * 0.06,
                                s * 0.42,
                                s * 0.09,
                            )),
                            radiusX: 2.0,
                            radiusY: 2.0,
                        },
                        &self.brushes.accent_red,
                    );
                }
                AppKind::Orca => {
                    // Deep slate squircle with luminous cyan Orca wave ring & fin arc.
                    self.brushes.brand_dynamic.SetColor(&hex(0x22D3EE, 1.0));
                    self.brushes.brand_dynamic.SetOpacity(0.85 * opacity);
                    self.d2d_ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect {
                                left: rect.left + 0.75,
                                top: rect.top + 0.75,
                                right: rect.right - 0.75,
                                bottom: rect.bottom - 0.75,
                            }),
                            radiusX: r - 0.75,
                            radiusY: r - 0.75,
                        },
                        &self.brushes.brand_dynamic,
                        1.1,
                        None,
                    );
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.22,
                                cy - s * 0.18,
                                s * 0.44,
                                s * 0.28,
                            )),
                            radiusX: s * 0.14,
                            radiusY: s * 0.14,
                        },
                        &self.brushes.brand_dynamic,
                    );
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.02,
                                cy - s * 0.02,
                                s * 0.18,
                                s * 0.12,
                            )),
                            radiusX: s * 0.06,
                            radiusY: s * 0.06,
                        },
                        &self.brushes.white,
                    );
                }
                AppKind::Telegram => {
                    let Ok(path) = self.d2d_factory.CreatePathGeometry() else {
                        return;
                    };
                    if let Ok(sink) = path.Open() {
                        sink.BeginFigure(
                            Vector2 { x: cx - s * 0.26, y: cy },
                            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
                        );
                        sink.AddLine(Vector2 { x: cx + s * 0.26, y: cy - s * 0.20 });
                        sink.AddLine(Vector2 { x: cx + s * 0.10, y: cy + s * 0.24 });
                        sink.AddLine(Vector2 { x: cx - s * 0.04, y: cy + s * 0.06 });
                        sink.EndFigure(
                            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED,
                        );
                        if sink.Close().is_ok() {
                            self.d2d_ctx.FillGeometry(&path, &self.brushes.white, None);
                        }
                    }
                }
                AppKind::Discord => {
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(Rect::from_xywh(
                                cx - s * 0.28,
                                cy - s * 0.18,
                                s * 0.56,
                                s * 0.36,
                            )),
                            radiusX: s * 0.14,
                            radiusY: s * 0.14,
                        },
                        &self.brushes.white,
                    );
                    self.brushes.brand_dynamic.SetColor(&hex(0x5865F2, 1.0));
                    for dx in [-s * 0.11, s * 0.11] {
                        self.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: to_d2d_rect(Rect::from_xywh(
                                    cx + dx - 2.2,
                                    cy - 2.2,
                                    4.4,
                                    4.4,
                                )),
                                radiusX: 2.2,
                                radiusY: 2.2,
                            },
                            &self.brushes.brand_dynamic,
                        );
                    }
                }
                AppKind::Codex => {
                    // Clean AI sparkle diamond.
                    let Ok(path) = self.d2d_factory.CreatePathGeometry() else {
                        return;
                    };
                    if let Ok(sink) = path.Open() {
                        sink.BeginFigure(
                            Vector2 { x: cx, y: cy - s * 0.26 },
                            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
                        );
                        sink.AddLine(Vector2 { x: cx + s * 0.08, y: cy - s * 0.08 });
                        sink.AddLine(Vector2 { x: cx + s * 0.26, y: cy });
                        sink.AddLine(Vector2 { x: cx + s * 0.08, y: cy + s * 0.08 });
                        sink.AddLine(Vector2 { x: cx, y: cy + s * 0.26 });
                        sink.AddLine(Vector2 { x: cx - s * 0.08, y: cy + s * 0.08 });
                        sink.AddLine(Vector2 { x: cx - s * 0.26, y: cy });
                        sink.AddLine(Vector2 { x: cx - s * 0.08, y: cy - s * 0.08 });
                        sink.EndFigure(
                            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED,
                        );
                        if sink.Close().is_ok() {
                            self.d2d_ctx.FillGeometry(&path, &self.brushes.white, None);
                        }
                    }
                }
                AppKind::System => {
                    self.draw_bell_icon(cx, cy, &self.brushes.white);
                }
                _ => {
                    self.draw_text(&app.monogram, &self.fmt_small_center, rect, &self.brushes.white);
                }
            }
        }
    }

    unsafe fn draw_bell_icon(&self, cx: f32, cy: f32, brush: &ID2D1SolidColorBrush) {
        unsafe {
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(cx - 5.5, cy - 6.0, 11.0, 10.5)),
                    radiusX: 4.5,
                    radiusY: 4.5,
                },
                brush,
            );
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(cx - 7.5, cy + 2.5, 15.0, 2.5)),
                    radiusX: 1.25,
                    radiusY: 1.25,
                },
                brush,
            );
            self.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(Rect::from_xywh(cx - 2.0, cy + 5.5, 4.0, 2.5)),
                    radiusX: 1.25,
                    radiusY: 1.25,
                },
                brush,
            );
        }
    }

    unsafe fn draw_text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        rect: Rect,
        brush: &ID2D1SolidColorBrush,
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

unsafe fn create_d2d_bitmap(ctx: &ID2D1DeviceContext, img: &RgbaImage) -> Option<ID2D1Bitmap1> {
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
        let size = D2D_SIZE_U {
            width: img.width,
            height: img.height,
        };
        ctx.CreateBitmap(size, Some(img.bgra.as_ptr().cast()), img.width * 4, &props)
            .ok()
    }
}

unsafe fn load_builtin_icons(ctx: &ID2D1DeviceContext) -> HashMap<AppKind, ID2D1Bitmap1> {
    let mut map = HashMap::new();
    for (kind, bytes) in [
        (AppKind::WeChat, ICON_WECHAT),
        (AppKind::QQ, ICON_QQ),
        (AppKind::Orca, ICON_ORCA),
        (AppKind::Feishu, ICON_FEISHU),
        (AppKind::DingTalk, ICON_DINGTALK),
        (AppKind::Telegram, ICON_TELEGRAM),
        (AppKind::Discord, ICON_DISCORD),
        (AppKind::Slack, ICON_SLACK),
        (AppKind::Teams, ICON_TEAMS),
        (AppKind::Codex, ICON_CODEX),
        (AppKind::VsCode, ICON_VSCODE),
        (AppKind::Browser, ICON_BROWSER),
        (AppKind::Steam, ICON_STEAM),
        (AppKind::Mail, ICON_MAIL),
        (AppKind::System, ICON_SYSTEM),
    ] {
        if let Some(img) = decode_image_bytes_to_pbgra(bytes)
            && let Some(bmp) = unsafe { create_d2d_bitmap(ctx, &img) }
        {
            map.insert(kind, bmp);
        }
    }
    map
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
            w!("Microsoft YaHei UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("zh-CN"),
        )?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(fmt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::adapt_notification;
    use crate::state::NotificationItem;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, RegisterClassW, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP,
        WS_EX_TOOLWINDOW, WS_POPUP,
    };

    unsafe extern "system" fn test_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: windows::Win32::Foundation::WPARAM,
        lp: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        unsafe { windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp) }
    }

    #[test]
    fn renderer_stress_all_views_apps_and_animations() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let hinst = GetModuleHandleW(None).unwrap();
            let class_name = w!("DynamicIslandTestRenderWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(test_wndproc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class_name,
                w!("test"),
                WS_POPUP,
                0,
                0,
                CANVAS_W as i32,
                CANVAS_H as i32,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .expect("create hidden test window");

            let mut renderer = Renderer::new(hwnd, 96.0).expect("init renderer");
            let mut state = IslandState::new();
            let mut now = Instant::now();

            // 1. Idle orb + gaze tracking + sleepy
            for frame in 0..80 {
                now += std::time::Duration::from_millis(8);
                let idle_ms = if frame >= 60 { 35_000 } else { 100 };
                state.update_user_interaction(
                    (frame as f32 - 40.0) * 6.0,
                    (frame as f32 - 20.0) * 4.0,
                    180.0,
                    idle_ms,
                );
                state.step(0.008, now);
                renderer.render(&state, now).expect("render idle frame");
            }

            // 2. Push notifications for EVERY mainstream app adapter (normal, high-prio, empty, long)
            let samples = [
                ("微信", "WeChat", "产品群", "[5条] 小王: [图片] 这是一个测试消息内容非常长非常长非常长用来测试换行裁剪和边界情况"),
                ("微信", "WeChat", "林夕", "邀请你语音通话"),
                ("QQ", "QQ", "老张", "[语音] 在吗"),
                ("Orca", "com.stablyai.orca", "Worker #1", "Needs you: confirm deployment"),
                ("Orca", "com.stablyai.orca", "Build", "Error: failed to compile"),
                ("飞书", "Feishu", "项目群", "@你 请确认文档"),
                ("钉钉", "DingTalk", "考勤", "审批提醒"),
                ("Telegram", "Telegram.TelegramDesktop", "Channel", "Hello"),
                ("Discord", "com.squirrel.Discord.Discord", "Dev", "PR merged!"),
                ("Slack", "Slack", "General", "mentioned you"),
                ("Teams", "Teams", "Standup", "会议即将开始"),
                ("Codex", "OpenAI.Codex_2p2nqsd0c76g0!App", "Task", "Done"),
                ("VS Code", "Microsoft.VSCode", "Build", "Finished"),
                ("Chrome", "Chrome", "Site", ""),
                ("邮件", "Outlook", "Inbox", "新邮件"),
                ("Steam", "Steam", "Game", "下载完成"),
                ("未知应用", "Unknown.App", "", ""),
            ];

            for (i, (raw_name, aumid, title, body)) in samples.iter().enumerate() {
                now += std::time::Duration::from_millis(16);
                let adapted = adapt_notification(raw_name, aumid, title, body);
                state.push_notification(
                    NotificationItem {
                        id: 100 + i as u32,
                        app: adapted.app,
                        title: adapted.title,
                        body: adapted.body,
                        tag: adapted.tag,
                        priority: adapted.priority,
                        time_label: "01:23".to_string(),
                        app_logo: None,
                        logo_id: 0,
                        is_demo: false,
                        is_flash_alert: false,
                    },
                    now,
                );
                // Render banner morph frames
                for _ in 0..8 {
                    now += std::time::Duration::from_millis(8);
                    state.step(0.008, now);
                    renderer.render(&state, now).expect("render banner frame");
                }
            }

            // 3. Hover & expand notification card, browse prev/next, render every frame
            state.hovered = true;
            state.sync_targets(now);
            for _ in 0..25 {
                now += std::time::Duration::from_millis(8);
                state.step(0.008, now);
                renderer.render(&state, now).expect("render expanded notif");
            }
            for _ in 0..samples.len() {
                state.select_next_notification();
                now += std::time::Duration::from_millis(8);
                state.step(0.008, now);
                renderer.render(&state, now).expect("render next notif");
            }
            for _ in 0..samples.len() {
                state.dismiss_selected_notification(now);
                now += std::time::Duration::from_millis(8);
                state.step(0.008, now);
                renderer.render(&state, now).expect("render after dismiss");
            }

            // 4. Expanded status view + media compact + expanded media
            state.hovered = true;
            for _ in 0..10 {
                now += std::time::Duration::from_millis(8);
                state.step(0.008, now);
                renderer.render(&state, now).expect("render expanded status");
            }
            state.media.active = true;
            state.media.playing = true;
            state.media.title = "测试歌曲名称超长测试测试".to_string();
            state.media.artist = "测试歌手".to_string();
            state.media.progress = Some(0.45);
            for _ in 0..15 {
                now += std::time::Duration::from_millis(8);
                state.step(0.008, now);
                renderer.render(&state, now).expect("render expanded media");
            }
            state.hovered = false;
            for _ in 0..15 {
                now += std::time::Duration::from_millis(8);
                state.step(0.008, now);
                renderer.render(&state, now).expect("render compact media");
            }

            // 5. Resize DPI
            renderer.resize_for_dpi(144.0).expect("resize dpi");
            renderer.render(&state, now).expect("render after dpi resize");

            let _ = DestroyWindow(hwnd);
            CoUninitialize();
        }
    }

    #[test]
    #[ignore]
    fn capture_real_screenshots() {
        use windows::Win32::Graphics::Direct2D::{
            D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_MAP_OPTIONS_READ,
        };

        unsafe fn save_frame(renderer: &Renderer, out_path: &std::path::Path) {
            unsafe {
                let Some(target) = &renderer.target_bmp else {
                    return;
                };
                let px_size = target.GetPixelSize();
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: renderer.dpi,
                    dpiY: renderer.dpi,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    colorContext: std::mem::ManuallyDrop::new(None),
                };
                let cpu_bmp = renderer
                    .d2d_ctx
                    .CreateBitmap(px_size, None, 0, &props)
                    .expect("create cpu readback bmp");
                cpu_bmp
                    .CopyFromBitmap(None, target, None)
                    .expect("copy target to cpu bmp");
                let mapped = cpu_bmp
                    .Map(D2D1_MAP_OPTIONS_READ)
                    .expect("map cpu bmp");

                let w = px_size.width as usize;
                let h = px_size.height as usize;
                let pitch = mapped.pitch as usize;
                let mut raw = Vec::with_capacity(8 + w * h * 4);
                raw.extend_from_slice(&(px_size.width).to_le_bytes());
                raw.extend_from_slice(&(px_size.height).to_le_bytes());
                for y in 0..h {
                    let row = std::slice::from_raw_parts(mapped.bits.add(y * pitch), w * 4);
                    raw.extend_from_slice(row);
                }
                let _ = cpu_bmp.Unmap();
                if let Some(parent) = out_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(out_path, raw).expect("write raw bgra frame");
            }
        }

        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let hinst = GetModuleHandleW(None).unwrap();
            let class_name = w!("DynamicIslandCaptureWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(test_wndproc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let dpi = 192.0f32; // crisp 2x Retina capture
            let scale = dpi / 96.0;
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class_name,
                w!("capture"),
                WS_POPUP,
                0,
                0,
                (CANVAS_W * scale) as i32,
                (CANVAS_H * scale) as i32,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .expect("create capture window");

            let out_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join("screenshots");
            let mut renderer = Renderer::new(hwnd, dpi).expect("init capture renderer");

            let settle = |r: &mut Renderer, s: &mut IslandState, t: &mut Instant, steps: usize| {
                for _ in 0..steps {
                    *t += std::time::Duration::from_millis(8);
                    s.step(0.008, *t);
                    r.render(s, *t).expect("render capture frame");
                }
            };

            let mut state = IslandState::new();
            let mut now = Instant::now();
            state.system.battery_percent = Some(86);
            state.system.volume_percent = 65;
            state.notif_status = NotificationAccessStatus::Active;

            // 1. Pure round Grok Bot orb (looking slightly down-right)
            state.update_user_interaction(160.0, 90.0, 184.0, 100);
            settle(&mut renderer, &mut state, &mut now, 120);
            save_frame(&renderer, &out_dir.join("01-orb.bgra"));

            // 2. WeChat notification banner
            let wx = adapt_notification("微信", "WeChat", "设计交流群", "[3条] 小陈: 这版扁平风灵动岛太干净了！");
            state.push_notification(
                NotificationItem {
                    id: 1,
                    app: wx.app,
                    title: wx.title,
                    body: wx.body,
                    tag: wx.tag,
                    priority: wx.priority,
                    time_label: "01:28".to_string(),
                    app_logo: None,
                    logo_id: 0,
                    is_demo: false,
                    is_flash_alert: false,
                },
                now,
            );
            settle(&mut renderer, &mut state, &mut now, 100);
            save_frame(&renderer, &out_dir.join("02-wechat.bgra"));

            // 3. QQ notification banner
            let qq = adapt_notification("QQ", "QQ", "老张", "[图片] 晚点一起开黑吗？");
            state.push_notification(
                NotificationItem {
                    id: 2,
                    app: qq.app,
                    title: qq.title,
                    body: qq.body,
                    tag: qq.tag,
                    priority: qq.priority,
                    time_label: "01:28".to_string(),
                    app_logo: None,
                    logo_id: 0,
                    is_demo: false,
                    is_flash_alert: false,
                },
                now,
            );
            settle(&mut renderer, &mut state, &mut now, 100);
            save_frame(&renderer, &out_dir.join("03-qq.bgra"));

            // 4. Orca high-priority notification banner (with sonar ripple!)
            let orca = adapt_notification("Orca", "com.stablyai.orca", "Dynamic Island PR", "Needs you: 请确认合并发布 v0.1.0");
            state.push_notification(
                NotificationItem {
                    id: 3,
                    app: orca.app,
                    title: orca.title,
                    body: orca.body,
                    tag: orca.tag,
                    priority: orca.priority,
                    time_label: "01:29".to_string(),
                    app_logo: None,
                    logo_id: 0,
                    is_demo: false,
                    is_flash_alert: false,
                },
                now,
            );
            settle(&mut renderer, &mut state, &mut now, 65);
            state.ripple_phase = 0.35;
            state.pulse_phase = 1.2;
            renderer.render(&state, now).expect("render orca ripple");
            save_frame(&renderer, &out_dir.join("04-orca.bgra"));

            // 4b. Unread compact round orb (STILL circular with embedded micro-badge & rim tint!)
            state.banner_until = None;
            state.ripple_phase = 1.0;
            state.hovered = false;
            state.sync_targets(now);
            settle(&mut renderer, &mut state, &mut now, 120);
            save_frame(&renderer, &out_dir.join("07-orb-unread.bgra"));

            // 5. Expanded multi-notification card (‹ 1 / 3 ›)
            state.hovered = true;
            state.sync_targets(now);
            settle(&mut renderer, &mut state, &mut now, 100);
            save_frame(&renderer, &out_dir.join("05-expanded-notif.bgra"));

            // 6. Expanded status view (clock, battery, volume, active listener)
            state.clear_all_notifications(now);
            state.hovered = true;
            state.sync_targets(now);
            settle(&mut renderer, &mut state, &mut now, 100);
            save_frame(&renderer, &out_dir.join("06-expanded-status.bgra"));

            // 8. Expanded media card
            state.media.active = true;
            state.media.playing = true;
            state.media.title = "Midnight City".to_string();
            state.media.artist = "M83 · Hurry Up, We're Dreaming".to_string();
            state.media.progress = Some(0.58);
            state.eq_phase = 1.2;
            state.hovered = true;
            state.sync_targets(now);
            settle(&mut renderer, &mut state, &mut now, 100);
            save_frame(&renderer, &out_dir.join("08-expanded-media.bgra"));

            let _ = DestroyWindow(hwnd);
            CoUninitialize();
        }
    }
}
