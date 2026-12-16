use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{s, w, ComInterface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_11_0,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob, ID3DInclude,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11InputLayout, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BIND_VERTEX_BUFFER, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC_ALPHA, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_COMPARISON_ALWAYS, D3D11_CPU_ACCESS_WRITE, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_INPUT_ELEMENT_DESC, D3D11_INPUT_PER_VERTEX_DATA, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_WRITE_DISCARD, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
    D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DYNAMIC,
    D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_ALPHA_MODE_UNSPECIFIED, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGIOutput, IDXGISwapChain1, IDXGISwapChain2, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_DISCARD, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
    PostQuitMessage, RegisterClassExW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
    TranslateMessage, UnregisterClassW, HWND_TOPMOST, LWA_COLORKEY, MSG, PM_REMOVE, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WNDCLASSEXW,
    WM_DESTROY, WM_ERASEBKGND, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, HTCLIENT, HTTRANSPARENT, LWA_ALPHA, MA_NOACTIVATE,
    WM_MOUSEACTIVATE, WM_NCHITTEST, WS_EX_NOACTIVATE,
};

// The overlay window is created WS_EX_LAYERED | WS_EX_TRANSPARENT and keeps
// that style for its whole life: the system excludes it from hit-testing for
// every process, so clicks always reach the game. Toggling WS_EX_TRANSPARENT
// at runtime on a layered DirectComposition window does not reliably update
// hit-testing, so the style is never touched after creation.
//
// Clicks on the open menu are captured by a separate small layered window
// (the "menu blocker") placed over the panel; it exists only while the menu
// is visible and never activates.
const MENU_BLOCK_CLASS: PCWSTR = w!("Cs2EspMenuBlockRs");
use crate::font::{self, FontAtlas, FIRST_CHAR};
use crate::math::Vec2;

// Layered fallback: near-black magenta is the color key. No primitive uses
// exactly (1,0,1), so black text and shadows stay opaque.
const KEY_R: f32 = 1.0 / 255.0;
const KEY_COLOR: [f32; 4] = [KEY_R, 0.0, KEY_R, 1.0];
const KEY_COLORREF: u32 = 0x0001_0001; // RGB(1, 0, 1)

// DirectComposition: premultiplied alpha over a transparent backbuffer.
const TRANSPARENT_CLEAR: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

const VS_SOURCE: &[u8] = b"
struct VSIn { float2 pos : POSITION; float2 uv : TEXCOORD0; float4 col : COLOR0; };
struct PSIn { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; float4 col : COLOR0; };
PSIn VSMain(VSIn i) {
    PSIn o;
    o.pos = float4(i.pos, 0.0, 1.0);
    o.uv = i.uv;
    o.col = i.col;
    return o;
}
";

// Composition: straight source color blended premultiplied into a transparent target.
const PS_PREMULTIPLIED: &[u8] = b"
Texture2D tex0 : register(t0);
SamplerState samp0 : register(s0);
float4 PSMain(float4 pos : SV_POSITION, float2 uv : TEXCOORD0, float4 col : COLOR0) : SV_TARGET {
    float a = tex0.Sample(samp0, uv).r * col.a;
    return float4(col.rgb * a, a);
}
";

// Layered color-key fallback: opaque target, straight alpha blend.
const PS_STRAIGHT: &[u8] = b"
Texture2D tex0 : register(t0);
SamplerState samp0 : register(s0);
float4 PSMain(float4 pos : SV_POSITION, float2 uv : TEXCOORD0, float4 col : COLOR0) : SV_TARGET {
    float a = tex0.Sample(samp0, uv).r;
    return float4(col.rgb, col.a * a);
}
";

#[derive(Clone, Copy, PartialEq)]
enum PresentMode {
    // GPU-composited, premultiplied alpha, flip model. Preferred.
    Composition,
    // GDI layered window with a color key. Fallback when DComp is unavailable.
    Layered,
}

#[derive(Clone, Copy, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    pub fn from_rgb(c: [f32; 3], a: f32) -> Color {
        Color {
            r: c[0],
            g: c[1],
            b: c[2],
            a,
        }
    }

    pub fn with_alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

struct Gfx {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    rtv_list: [Option<ID3D11RenderTargetView>; 1],
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    blend: ID3D11BlendState,
    sampler_list: [Option<ID3D11SamplerState>; 1],
    srv_list: [Option<ID3D11ShaderResourceView>; 1],
    vb: Option<ID3D11Buffer>,
    vb_capacity: usize,
    clear_color: [f32; 4],
    // DirectComposition objects must stay alive while presenting.
    _dcomp: Option<IDCompositionDevice>,
    _dcomp_target: Option<IDCompositionTarget>,
    _dcomp_visual: Option<IDCompositionVisual>,
}

fn compile_shader(src: &[u8], entry: PCSTR, target: PCSTR) -> Result<ID3DBlob, String> {
    let mut blob: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    unsafe {
        D3DCompile(
            src.as_ptr() as *const c_void,
            src.len(),
            s!(""),
            None,
            None::<&ID3DInclude>,
            entry,
            target,
            0,
            0,
            &mut blob,
            Some(&mut errors),
        )
    }
    .map_err(|e| format!("D3DCompile failed: {e}"))?;
    blob.ok_or_else(|| "D3DCompile returned no blob".to_string())
}

fn create_vb(device: &ID3D11Device, capacity: usize) -> Option<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: (capacity * size_of::<Vertex>()) as u32,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buffer: Option<ID3D11Buffer> = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buffer)) }.ok()?;
    buffer
}

impl Gfx {
    fn new(mode: PresentMode, hwnd: HWND, width: i32, height: i32, font: &FontAtlas) -> Result<Gfx, String> {
        let w = width.max(1) as u32;
        let h = height.max(1) as u32;

        let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut obtained = D3D_FEATURE_LEVEL_11_0;
        unsafe {
            D3D11CreateDevice(
                None::<&windows::Win32::Graphics::Dxgi::IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE(0),
                Default::default(),
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut obtained),
                Some(&mut context),
            )
        }
        .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;
        let device = device.ok_or("no D3D11 device")?;
        let context = context.ok_or("no D3D11 context")?;

        let dxgi_device: IDXGIDevice = device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
        let adapter = unsafe { dxgi_device.GetAdapter() }.map_err(|e| format!("GetAdapter: {e}"))?;
        let factory: IDXGIFactory2 =
            unsafe { adapter.GetParent() }.map_err(|e| format!("IDXGIFactory2: {e}"))?;

        let (swap_chain, dcomp_objs, premultiplied, clear_color) = match mode {
            PresentMode::Composition => {
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: w,
                    Height: h,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    Stereo: BOOL(0),
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    Flags: 0,
                };
                let swap_chain: IDXGISwapChain1 = unsafe {
                    factory.CreateSwapChainForComposition(&device, &desc, None::<&IDXGIOutput>)
                }
                .map_err(|e| format!("CreateSwapChainForComposition failed: {e}"))?;

                // One frame in flight = lowest latency.
                if let Ok(sc2) = swap_chain.cast::<IDXGISwapChain2>() {
                    unsafe {
                        let _ = sc2.SetMaximumFrameLatency(1);
                    }
                }

                let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device) }
                    .map_err(|e| format!("DCompositionCreateDevice failed: {e}"))?;
                let target = unsafe { dcomp.CreateTargetForHwnd(hwnd, BOOL(1)) }
                    .map_err(|e| format!("CreateTargetForHwnd failed: {e}"))?;
                let visual2 = unsafe { dcomp.CreateVisual() }
                    .map_err(|e| format!("CreateVisual failed: {e}"))?;
                let visual: IDCompositionVisual = visual2
                    .cast()
                    .map_err(|e| format!("IDCompositionVisual cast failed: {e}"))?;
                unsafe {
                    visual
                        .SetContent(&swap_chain)
                        .map_err(|e| format!("SetContent failed: {e}"))?;
                    target
                        .SetRoot(&visual)
                        .map_err(|e| format!("SetRoot failed: {e}"))?;
                    dcomp.Commit().map_err(|e| format!("DComp Commit failed: {e}"))?;
                }
                (
                    swap_chain,
                    Some((dcomp, target, visual)),
                    true,
                    TRANSPARENT_CLEAR,
                )
            }
            PresentMode::Layered => {
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: w,
                    Height: h,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    Stereo: BOOL(0),
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 1,
                    Scaling: DXGI_SCALING_STRETCH,
                    // DISCARD (not flip model) is what makes LWA_COLORKEY work.
                    SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_UNSPECIFIED,
                    Flags: 0,
                };
                let swap_chain: IDXGISwapChain1 = unsafe {
                    factory.CreateSwapChainForHwnd(&device, hwnd, &desc, None, None::<&IDXGIOutput>)
                }
                .map_err(|e| format!("CreateSwapChainForHwnd failed: {e}"))?;
                (swap_chain, None, false, KEY_COLOR)
            }
        };

        let backbuffer: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0) }
            .map_err(|e| format!("GetBuffer failed: {e}"))?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe { device.CreateRenderTargetView(&backbuffer, None, Some(&mut rtv)) }
            .map_err(|e| format!("CreateRenderTargetView failed: {e}"))?;
        let rtv = rtv.ok_or("no render target view")?;

        let vs_blob = compile_shader(VS_SOURCE, s!("VSMain"), s!("vs_4_0"))?;
        let ps_src = if premultiplied { PS_PREMULTIPLIED } else { PS_STRAIGHT };
        let ps_blob = compile_shader(ps_src, s!("PSMain"), s!("ps_4_0"))?;
        let vs_bytes: &[u8] = unsafe {
            std::slice::from_raw_parts(vs_blob.GetBufferPointer() as *const u8, vs_blob.GetBufferSize())
        };
        let ps_bytes: &[u8] = unsafe {
            std::slice::from_raw_parts(ps_blob.GetBufferPointer() as *const u8, ps_blob.GetBufferSize())
        };

        let mut vs: Option<ID3D11VertexShader> = None;
        unsafe {
            device.CreateVertexShader(
                vs_bytes,
                None::<&windows::Win32::Graphics::Direct3D11::ID3D11ClassLinkage>,
                Some(&mut vs),
            )
        }
        .map_err(|e| format!("CreateVertexShader failed: {e}"))?;
        let vs = vs.ok_or("no vertex shader")?;

        let mut ps: Option<ID3D11PixelShader> = None;
        unsafe {
            device.CreatePixelShader(
                ps_bytes,
                None::<&windows::Win32::Graphics::Direct3D11::ID3D11ClassLinkage>,
                Some(&mut ps),
            )
        }
        .map_err(|e| format!("CreatePixelShader failed: {e}"))?;
        let ps = ps.ok_or("no pixel shader")?;

        let elements = [
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("POSITION"),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("TEXCOORD"),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 8,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("COLOR"),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 16,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
        ];
        let mut layout: Option<ID3D11InputLayout> = None;
        unsafe { device.CreateInputLayout(&elements, vs_bytes, Some(&mut layout)) }
            .map_err(|e| format!("CreateInputLayout failed: {e}"))?;
        let layout = layout.ok_or("no input layout")?;

        let mut blend_desc = D3D11_BLEND_DESC::default();
        blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: BOOL(1),
            SrcBlend: if premultiplied { D3D11_BLEND_ONE } else { D3D11_BLEND_SRC_ALPHA },
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut blend: Option<ID3D11BlendState> = None;
        unsafe { device.CreateBlendState(&blend_desc, Some(&mut blend)) }
            .map_err(|e| format!("CreateBlendState failed: {e}"))?;
        let blend = blend.ok_or("no blend state")?;

        let sampler_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_ALWAYS,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        unsafe { device.CreateSamplerState(&sampler_desc, Some(&mut sampler)) }
            .map_err(|e| format!("CreateSamplerState failed: {e}"))?;
        let sampler = sampler.ok_or("no sampler state")?;

        let sub = D3D11_SUBRESOURCE_DATA {
            pSysMem: font.pixels.as_ptr() as *const c_void,
            SysMemPitch: font.width,
            SysMemSlicePitch: 0,
        };
        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: font.width,
            Height: font.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut atlas_tex: Option<ID3D11Texture2D> = None;
        unsafe { device.CreateTexture2D(&tex_desc, Some(&sub), Some(&mut atlas_tex)) }
            .map_err(|e| format!("CreateTexture2D failed: {e}"))?;
        let atlas_tex = atlas_tex.ok_or("no atlas texture")?;
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe { device.CreateShaderResourceView(&atlas_tex, None, Some(&mut srv)) }
            .map_err(|e| format!("CreateShaderResourceView failed: {e}"))?;
        let srv = srv.ok_or("no atlas srv")?;

        let vb_capacity = 4096;
        let vb = create_vb(&device, vb_capacity).ok_or("CreateBuffer (vertex) failed")?;

        let (_dcomp, _dcomp_target, _dcomp_visual) = match dcomp_objs {
            Some((d, t, v)) => (Some(d), Some(t), Some(v)),
            None => (None, None, None),
        };

        Ok(Gfx {
            device,
            context,
            swap_chain,
            rtv_list: [Some(rtv)],
            vs,
            ps,
            layout,
            blend,
            sampler_list: [Some(sampler)],
            srv_list: [Some(srv)],
            vb: Some(vb),
            vb_capacity,
            clear_color,
            _dcomp,
            _dcomp_target,
            _dcomp_visual,
        })
    }

    fn resize(&mut self, width: i32, height: i32) -> bool {
        unsafe {
            let _ = self.context.OMSetRenderTargets(
                None,
                None::<&windows::Win32::Graphics::Direct3D11::ID3D11DepthStencilView>,
            );
        }
        self.rtv_list[0] = None;
        let ok = unsafe {
            self.swap_chain.ResizeBuffers(
                0,
                width.max(1) as u32,
                height.max(1) as u32,
                DXGI_FORMAT_UNKNOWN,
                0,
            )
        };
        if ok.is_err() {
            return false;
        }
        let Ok(backbuffer) = (unsafe { self.swap_chain.GetBuffer::<ID3D11Texture2D>(0) }) else {
            return false;
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        if unsafe { self.device.CreateRenderTargetView(&backbuffer, None, Some(&mut rtv)) }.is_err() {
            return false;
        }
        self.rtv_list[0] = rtv;
        self.rtv_list[0].is_some()
    }
}

pub struct Overlay {
    hwnd: HWND,
    instance: HINSTANCE,
    width: i32,
    height: i32,
    pos: (i32, i32),
    gfx: Option<Gfx>,
    mode: PresentMode,
    vertices: Vec<Vertex>,
    font: FontAtlas,
    white_uv: (f32, f32),
    visible: bool,
    // Small layered window shown only over the open menu panel to absorb
    // clicks meant for the menu instead of letting them fire the weapon.
    block_hwnd: HWND,
    block_rect: (i32, i32, i32, i32),
    block_visible: bool,
    pub gpu_error: Option<String>,
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        // Never take foreground activation away from the game.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// Window procedure for the menu blocker: a normal hit-testable client so it
// receives the clicks over the panel (our menu reads button state globally via
// GetAsyncKeyState, so the window only has to stop those clicks reaching the
// game). It must not activate or close the app.
unsafe extern "system" fn blocker_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_overlay_window(instance: HINSTANCE, ex_style: WINDOW_EX_STYLE) -> Result<HWND, String> {
    unsafe {
        let hwnd = CreateWindowExW(
            ex_style,
            w!("Cs2EspOverlayRs"),
            w!("cs2 esp"),
            WS_POPUP,
            0,
            0,
            800,
            600,
            HWND(0),
            None,
            instance,
            None,
        );
        if hwnd.0 == 0 {
            return Err("CreateWindowExW failed".to_string());
        }
        Ok(hwnd)
    }
}

impl Overlay {
    pub fn new() -> Result<Overlay, String> {
        let font = font::build().ok_or_else(|| {
            "no usable system font found (tried segoeui, arial, tahoma, consola)".to_string()
        })?;

        let instance = unsafe {
            let module = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
            let instance = HINSTANCE::from(module);
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: instance,
                lpszClassName: w!("Cs2EspOverlayRs"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            let block_wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(blocker_proc),
                hInstance: instance,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: MENU_BLOCK_CLASS,
                ..Default::default()
            };
            RegisterClassExW(&block_wc);
            instance
        };

        // Preferred path: GPU-composited premultiplied-alpha overlay. The window
        // is created without a redirection bitmap for DirectComposition.
        // CS2_ESP_LAYERED=1 forces the color-key fallback (for testing).
        let force_layered = std::env::var_os("CS2_ESP_LAYERED").is_some();
        let mut comp_err = "forced by CS2_ESP_LAYERED".to_string();
        if !force_layered {
            // WS_EX_LAYERED | WS_EX_TRANSPARENT makes the window skip
            // hit-testing for every process (WS_EX_TRANSPARENT alone does not
            // for a non-layered top-level window); WS_EX_NOREDIRECTIONBITMAP
            // keeps DWM from allocating a redirection surface, so the layered
            // style costs nothing visually while DirectComposition presents.
            let hwnd = create_overlay_window(
                instance,
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE
                    | WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED,
            )?;
            // A layered window without attributes set is never composed;
            // DirectComposition supplies the pixels and this alpha is never
            // applied to them.
            let layered_ok = unsafe {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).is_ok()
            };
            if !layered_ok {
                comp_err = "SetLayeredWindowAttributes(LWA_ALPHA) failed".to_string();
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            } else {
                match Gfx::new(PresentMode::Composition, hwnd, 800, 600, &font) {
                    Ok(g) => {
                        return Ok(Overlay::assemble(hwnd, instance, font, g, PresentMode::Composition));
                    }
                    Err(e) => {
                        comp_err = e;
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                }
            }
        }

        // Fallback: GDI layered window with a color key. Needs its own window
        // created with WS_EX_LAYERED (no redirection-bitmap suppression).
        let hwnd = create_overlay_window(
            instance,
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        )?;
        if let Err(e) = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(KEY_COLORREF), 0, LWA_COLORKEY) } {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return Err(format!(
                "DirectComposition ({comp_err}) and layered fallback (SetLayeredWindowAttributes: {e}) both failed"
            ));
        }
        match Gfx::new(PresentMode::Layered, hwnd, 800, 600, &font) {
            Ok(g) => Ok(Overlay::assemble(hwnd, instance, font, g, PresentMode::Layered)),
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                Err(format!(
                    "DirectComposition ({comp_err}) and layered fallback ({e}) both failed"
                ))
            }
        }
    }

    fn assemble(hwnd: HWND, instance: HINSTANCE, font: FontAtlas, gfx: Gfx, mode: PresentMode) -> Overlay {
        let block_hwnd = unsafe {
            let h = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                MENU_BLOCK_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                HWND(0),
                None,
                instance,
                None,
            );
            // Alpha 1/255: invisible over the drawn panel, but non-zero so
            // the window is hit-testable. Alpha 0 would be click-through.
            if h.0 != 0 {
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
            }
            h
        };
        Overlay {
            hwnd,
            instance,
            width: 800,
            height: 600,
            pos: (0, 0),
            gfx: Some(gfx),
            mode,
            vertices: Vec::with_capacity(4096),
            white_uv: (0.5 / font.width as f32, 0.5 / font.height as f32),
            font,
            visible: false,
            block_hwnd,
            block_rect: (0, 0, 0, 0),
            block_visible: false,
            gpu_error: None,
        }
    }

    // Screen-pixel position of the overlay window's top-left corner.
    pub fn origin(&self) -> (i32, i32) {
        self.pos
    }

    // Shows/hides the click-absorbing window over the menu panel (screen pixels).
    pub fn set_menu_capture(&mut self, active: bool, x: i32, y: i32, w: i32, h: i32) {
        if self.block_hwnd.0 == 0 {
            return;
        }
        if !active || !self.visible {
            if self.block_visible {
                unsafe {
                    let _ = ShowWindow(self.block_hwnd, SW_HIDE);
                }
                self.block_visible = false;
            }
            return;
        }
        let rect = (x, y, w.max(1), h.max(1));
        if self.block_visible && self.block_rect == rect {
            return;
        }
        self.block_rect = rect;
        self.block_visible = true;
        unsafe {
            let _ = SetWindowPos(
                self.block_hwnd,
                HWND_TOPMOST,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
            );
        }
    }

    fn ensure_gfx(&mut self) -> bool {
        if self.gfx.is_some() {
            return true;
        }
        match Gfx::new(self.mode, self.hwnd, self.width, self.height, &self.font) {
            Ok(g) => {
                self.gpu_error = None;
                self.gfx = Some(g);
                true
            }
            Err(e) => {
                self.gpu_error = Some(e);
                false
            }
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    // "dcomp" = GPU-composited premultiplied alpha, "layered" = color-key fallback.
    pub fn mode_label(&self) -> &'static str {
        match self.mode {
            PresentMode::Composition => "dcomp",
            PresentMode::Layered => "layered",
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn pump(&mut self) -> bool {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    return false;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        true
    }

    // Moves/resizes the overlay onto the game client rect (screen pixels).
    pub fn set_rect(&mut self, x: i32, y: i32, width: i32, height: i32) {
        let width = width.max(1);
        let height = height.max(1);
        if (x, y, width, height) == (self.pos.0, self.pos.1, self.width, self.height) {
            return;
        }
        let resized = width != self.width || height != self.height;
        let moved = x != self.pos.0 || y != self.pos.1;
        self.pos = (x, y);
        self.width = width;
        self.height = height;

        if resized && self.gfx.is_some() {
            let ok = self.gfx.as_mut().map(|g| g.resize(width, height)).unwrap_or(false);
            if !ok {
                self.gfx = None;
                self.ensure_gfx();
            }
        }
        if moved || resized || !self.visible {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );
            }
            self.visible = true;
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        if !visible && self.block_visible {
            // A hidden overlay must never leave the menu blocker on screen.
            unsafe {
                let _ = ShowWindow(self.block_hwnd, SW_HIDE);
            }
            self.block_visible = false;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    // Clears the swap chain and starts collecting geometry.
    pub fn begin_frame(&mut self) -> bool {
        if !self.ensure_gfx() {
            return false;
        }
        self.vertices.clear();
        let Some(gfx) = &self.gfx else {
            return false;
        };

        unsafe {
            if let Some(rtv) = &gfx.rtv_list[0] {
                gfx.context.ClearRenderTargetView(rtv, &gfx.clear_color);
            } else {
                return false;
            }
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.width as f32,
                Height: self.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            gfx.context.RSSetViewports(Some(&[vp]));
            gfx.context.OMSetRenderTargets(
                Some(&gfx.rtv_list),
                None::<&windows::Win32::Graphics::Direct3D11::ID3D11DepthStencilView>,
            );
            gfx.context.OMSetBlendState(&gfx.blend, None, 0xFFFF_FFFF);
            gfx.context.IASetInputLayout(&gfx.layout);
            gfx.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            gfx.context.VSSetShader(&gfx.vs, None);
            gfx.context.PSSetShader(&gfx.ps, None);
            gfx.context.PSSetSamplers(0, Some(&gfx.sampler_list));
            gfx.context.PSSetShaderResources(0, Some(&gfx.srv_list));
        }
        true
    }

    // Uploads all collected triangles in one draw call and presents.
    // vsync = true blocks on the display refresh; false presents immediately.
    pub fn end_frame(&mut self, vsync: bool) {
        if let Some(gfx) = &mut self.gfx {
            let count = self.vertices.len();
            if count > 0 {
                let bytes = count * size_of::<Vertex>();
                if count > gfx.vb_capacity {
                    let capacity = (count.next_power_of_two()).min(1 << 20);
                    match create_vb(&gfx.device, capacity) {
                        Some(buffer) => {
                            gfx.vb = Some(buffer);
                            gfx.vb_capacity = capacity;
                        }
                        None => {
                            self.vertices.clear();
                            self.gfx = None;
                            return;
                        }
                    }
                }
                unsafe {
                    if let Some(vb) = &gfx.vb {
                        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                        if gfx
                            .context
                            .Map(vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                            .is_ok()
                        {
                            std::ptr::copy_nonoverlapping(
                                self.vertices.as_ptr() as *const u8,
                                mapped.pData as *mut u8,
                                bytes,
                            );
                            gfx.context.Unmap(vb, 0);
                        }
                        let slot = Some(vb.clone());
                        let stride = size_of::<Vertex>() as u32;
                        let offset = 0u32;
                        gfx.context
                            .IASetVertexBuffers(0, 1, Some(&slot), Some(&stride), Some(&offset));
                        gfx.context.Draw(count as u32, 0);
                    }
                }
            }
            self.vertices.clear();
            let hr = unsafe { gfx.swap_chain.Present(if vsync { 1 } else { 0 }, 0) };
            if hr.is_err() {
                // Device removed/reset: drop everything and rebuild next frame.
                self.gfx = None;
                self.gpu_error = Some("device lost, recreating".to_string());
            }
        }
    }

    // ---- geometry ----

    fn push(&mut self, x: f32, y: f32, u: f32, v: f32, c: Color) {
        let w = self.width as f32;
        let h = self.height as f32;
        let nx = (x / w) * 2.0 - 1.0;
        let ny = 1.0 - (y / h) * 2.0;
        self.vertices.push(Vertex {
            x: nx,
            y: ny,
            u,
            v,
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        });
    }

    fn tri_solid(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        let (u, v) = self.white_uv;
        self.push(a.x, a.y, u, v, color);
        self.push(b.x, b.y, u, v, color);
        self.push(c.x, c.y, u, v, color);
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if w <= 0.0 || h <= 0.0 || color.a <= 0.0 {
            return;
        }
        let (u, v) = self.white_uv;
        let x1 = x + w;
        let y1 = y + h;
        self.push(x, y, u, v, color);
        self.push(x1, y, u, v, color);
        self.push(x, y1, u, v, color);
        self.push(x1, y, u, v, color);
        self.push(x1, y1, u, v, color);
        self.push(x, y1, u, v, color);
    }

    pub fn frame_rect(&mut self, x: f32, y: f32, w: f32, h: f32, thickness: f32, color: Color) {
        let t = thickness.max(1.0);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.fill_rect(x, y, w, t, color); // top
        self.fill_rect(x, y + h - t, w, t, color); // bottom
        self.fill_rect(x, y + t, t, (h - 2.0 * t).max(0.0), color); // left
        self.fill_rect(x + w - t, y + t, t, (h - 2.0 * t).max(0.0), color); // right
    }

    pub fn corner_box(&mut self, x: f32, y: f32, w: f32, h: f32, thickness: f32, arm: f32, color: Color) {
        let t = thickness.max(1.0);
        let arm = arm.min(w * 0.5).min(h * 0.5).max(t);
        // top-left
        self.fill_rect(x, y, arm, t, color);
        self.fill_rect(x, y, t, arm, color);
        // top-right
        self.fill_rect(x + w - arm, y, arm, t, color);
        self.fill_rect(x + w - t, y, t, arm, color);
        // bottom-left
        self.fill_rect(x, y + h - t, arm, t, color);
        self.fill_rect(x, y + h - arm, t, arm, color);
        // bottom-right
        self.fill_rect(x + w - arm, y + h - t, arm, t, color);
        self.fill_rect(x + w - t, y + h - arm, t, arm, color);
    }

    pub fn line(&mut self, a: Vec2, b: Vec2, thickness: f32, color: Color) {
        let t = thickness.max(1.0);
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.001 || !len.is_finite() || color.a <= 0.0 {
            return;
        }
        let nx = -dy / len * (t * 0.5);
        let ny = dx / len * (t * 0.5);
        let p0 = Vec2::new(a.x + nx, a.y + ny);
        let p1 = Vec2::new(a.x - nx, a.y - ny);
        let p2 = Vec2::new(b.x + nx, b.y + ny);
        let p3 = Vec2::new(b.x - nx, b.y - ny);
        self.tri_solid(p0, p1, p2, color);
        self.tri_solid(p2, p1, p3, color);
    }

    pub fn circle(&mut self, center: Vec2, radius: f32, thickness: f32, color: Color, segments: u32) {
        if radius < 1.0 || segments < 3 {
            return;
        }
        let step = std::f32::consts::TAU / segments as f32;
        let mut prev = Vec2::new(center.x + radius, center.y);
        for i in 1..=segments {
            let angle = step * i as f32;
            let next = Vec2::new(center.x + radius * angle.cos(), center.y + radius * angle.sin());
            self.line(prev, next, thickness, color);
            prev = next;
        }
    }

    pub fn dot(&mut self, center: Vec2, radius: f32, color: Color) {
        self.fill_rect(center.x - radius, center.y - radius, radius * 2.0, radius * 2.0, color);
    }

    // ---- text ----

    pub fn line_height(&self) -> f32 {
        self.font.line_height
    }

    pub fn text_width(&self, text: &str, scale: f32) -> f32 {
        let mut width = 0.0;
        for ch in text.chars() {
            let code = ch as u32;
            if !(FIRST_CHAR as u32..=crate::font::LAST_CHAR as u32).contains(&code) {
                if ch == ' ' {
                    width += self.font.glyphs[0].advance * scale;
                }
                continue;
            }
            width += self.font.glyphs[(code - FIRST_CHAR as u32) as usize].advance * scale;
        }
        width
    }

    pub fn text(&mut self, x: f32, y: f32, scale: f32, color: Color, text: &str) {
        let mut pen_x = x;
        for ch in text.chars() {
            let code = ch as u32;
            if code < FIRST_CHAR as u32 || code > crate::font::LAST_CHAR as u32 {
                continue;
            }
            let g = self.font.glyphs[(code - FIRST_CHAR as u32) as usize];
            if g.size[0] > 0.0 && g.size[1] > 0.0 {
                let x0 = pen_x + g.off[0] * scale;
                let y0 = y + g.off[1] * scale;
                let x1 = x0 + g.size[0] * scale;
                let y1 = y0 + g.size[1] * scale;
                self.push(x0, y0, g.uv0[0], g.uv0[1], color);
                self.push(x1, y0, g.uv1[0], g.uv0[1], color);
                self.push(x0, y1, g.uv0[0], g.uv1[1], color);
                self.push(x1, y0, g.uv1[0], g.uv0[1], color);
                self.push(x1, y1, g.uv1[0], g.uv1[1], color);
                self.push(x0, y1, g.uv0[0], g.uv1[1], color);
            }
            pen_x += g.advance * scale;
        }
    }

    pub fn text_shadow(&mut self, x: f32, y: f32, scale: f32, color: Color, text: &str) {
        let off = 1.0 + 0.4 * scale;
        self.text(x + off, y + off, scale, Color::rgba(0.0, 0.0, 0.0, 0.85), text);
        self.text(x, y, scale, color, text);
    }

    pub fn text_centered(&mut self, center_x: f32, y: f32, scale: f32, color: Color, text: &str) {
        let w = self.text_width(text, scale);
        self.text_shadow(center_x - w * 0.5, y, scale, color, text);
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.gfx = None;
        unsafe {
            if self.block_hwnd.0 != 0 {
                let _ = DestroyWindow(self.block_hwnd);
            }
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(MENU_BLOCK_CLASS, self.instance);
            let _ = UnregisterClassW(w!("Cs2EspOverlayRs"), self.instance);
        }
    }
}
