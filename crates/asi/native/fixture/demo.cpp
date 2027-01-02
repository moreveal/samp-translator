#include "../editor/input.h"
#include "imgui.h"
#include <cstdio>

bool previewLateFrame();
void releasePreview();
bool previewChat(IDirect3DDevice9 *,const Frame &,POINT,bool,Hit &);
bool testChatFont(IDirect3DDevice9 *, const Frame &);
int previewMaterials(IDirect3DDevice9 *);
extern "C" bool preview_setting(unsigned profile, unsigned expected);

template<class Inspect>
static bool readTarget(IDirect3DDevice9 *dev, Inspect inspect) {
    IDirect3DSurface9 *src = nullptr, *dst = nullptr;
    if (FAILED(dev->GetRenderTarget(0, &src)))
        return false;
    D3DSURFACE_DESC info{};
    src->GetDesc(&info);
    bool ok = false;
    if (SUCCEEDED(dev->CreateOffscreenPlainSurface(info.Width, info.Height, info.Format, D3DPOOL_SYSTEMMEM,
                                                   &dst, nullptr))) {
        D3DLOCKED_RECT data{};
        if (SUCCEEDED(dev->GetRenderTargetData(src, dst)) &&
            SUCCEEDED(dst->LockRect(&data, nullptr, D3DLOCK_READONLY))) {
            ok = inspect(info, data);
            dst->UnlockRect();
        }
        dst->Release();
    }
    src->Release();
    return ok;
}

static bool capture(IDirect3DDevice9 *dev, const wchar_t *name) {
    return readTarget(dev, [&](const D3DSURFACE_DESC &info, const D3DLOCKED_RECT &data) {
        FILE *file = nullptr;
        if (_wfopen_s(&file, name, L"wb")) return false;
        BITMAPFILEHEADER head{0x4d42, 54 + info.Width * info.Height * 4, 0, 0, 54};
        BITMAPINFOHEADER shape{40, LONG(info.Width), -LONG(info.Height), 1, 32, BI_RGB};
        fwrite(&head, 14, 1, file);
        fwrite(&shape, 40, 1, file);
        for (unsigned y = 0; y < info.Height; y++)
            fwrite((char *)data.pBits + y * data.Pitch, 4, info.Width, file);
        return fclose(file) == 0;
    });
}

// Inspect the rendered pixels, not just ImGui's requested position. A cached
// copy at the drag origin would keep the visible bounds from moving.
static bool menuBounds(IDirect3DDevice9 *dev, RECT &bounds) {
    return readTarget(dev, [&](const D3DSURFACE_DESC &info, const D3DLOCKED_RECT &data) {
        if (info.Format != D3DFMT_X8R8G8B8 && info.Format != D3DFMT_A8R8G8B8) return false;
        bounds = {LONG(info.Width), LONG(info.Height), 0, 0};
        for (LONG y = 0; y < LONG(info.Height); ++y) {
            auto row = reinterpret_cast<const DWORD *>(static_cast<const char *>(data.pBits) + y * data.Pitch);
            for (LONG x = 0; x < LONG(info.Width); ++x) {
                if ((row[x] & 0xffffff) == 0x293949) continue;
                bounds.left = std::min(bounds.left, x);
                bounds.top = std::min(bounds.top, y);
                bounds.right = std::max(bounds.right, x + 1);
                bounds.bottom = y + 1;
            }
        }
        return true;
    });
}

// A cached chat surface can be exactly the size of the back buffer. End its
// scene before the game finishes the visible frame.
static bool endCachedScene(IDirect3DDevice9 *d, bool present = false) {
    IDirect3DSurface9 *screen = nullptr, *cache = nullptr;
    D3DSURFACE_DESC info{};
    RECT pixels{};
    if (FAILED(d->GetRenderTarget(0, &screen))) return false;
    bool ok = SUCCEEDED(screen->GetDesc(&info)) &&
              SUCCEEDED(d->CreateRenderTarget(info.Width, info.Height, info.Format,
                        D3DMULTISAMPLE_NONE, 0, FALSE, &cache, nullptr)) &&
              SUCCEEDED(d->SetRenderTarget(0, cache)) &&
              SUCCEEDED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0)) &&
              SUCCEEDED(d->EndScene()) && menuBounds(d, pixels) && IsRectEmpty(&pixels) && !previewLateFrame();
    if (ok && present) {
        D3DVIEWPORT9 viewport{7, 9, info.Width - 12, info.Height - 16, 0.f, 1.f}, after{};
        if (FAILED(d->SetViewport(&viewport))) ok = false;
        drawUiBeforePresent(d);
        IDirect3DSurface9 *active = nullptr;
        ok = ok && previewLateFrame() && SUCCEEDED(d->GetRenderTarget(0, &active)) && active == cache &&
             SUCCEEDED(d->GetViewport(&after)) && !memcmp(&viewport, &after, sizeof viewport) &&
             menuBounds(d, pixels) && IsRectEmpty(&pixels);
        if (active) active->Release();
    }
    if (FAILED(d->SetRenderTarget(0, screen))) ok = false;
    screen->Release();
    if (cache) cache->Release();
    return ok && (present || SUCCEEDED(d->BeginScene()));
}
// CreateDevice and Reset both mutate their presentation parameters. A later
// reset must start from the fixture's original window and back buffer format.
static D3DPRESENT_PARAMETERS previewParameters(HWND window) {
    D3DPRESENT_PARAMETERS params{};
    params.Windowed = TRUE;
    params.SwapEffect = D3DSWAPEFFECT_DISCARD;
    params.hDeviceWindow = window;
    params.BackBufferFormat = D3DFMT_X8R8G8B8;
    params.BackBufferCount = 1;
    params.PresentationInterval = D3DPRESENT_INTERVAL_IMMEDIATE;
    return params;
}

// An exclusive fullscreen game can keep the adapter unavailable for the
// whole run. Only the hidden fixture can borrow a windowed 9Ex device.
static HRESULT createPreviewDevice(IDirect3D9 *api, HWND window, IDirect3DDevice9 **out, bool check) {
    for (unsigned attempt = 0;; ++attempt) {
        auto params = previewParameters(window);
        auto result = api->CreateDevice(D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, window,
                                        D3DCREATE_SOFTWARE_VERTEXPROCESSING, &params, out);
        if (!check || result != D3DERR_DEVICELOST || attempt >= 120)
            return result;
        if (attempt == 1) {
            using CreateEx = HRESULT(WINAPI *)(UINT, IDirect3D9Ex **);
            auto module = GetModuleHandleW(L"d3d9.dll");
            auto create = module ? reinterpret_cast<CreateEx>(GetProcAddress(module, "Direct3DCreate9Ex")) : nullptr;
            IDirect3D9Ex *ex = nullptr;
            if (create && SUCCEEDED(create(D3D_SDK_VERSION, &ex)) && ex) {
                params = previewParameters(window);
                result = ex->CreateDevice(D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, window,
                                          D3DCREATE_SOFTWARE_VERTEXPROCESSING, &params, out);
                ex->Release();
                if (SUCCEEDED(result))
                    return result;
            }
        }
        Sleep(250);
    }
}

template<class Draw>
static bool checkCapture(const wchar_t *path, int width, int height, Draw draw, bool testReset = false) {
    HWND window = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, width, height,
                                nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!window)
        return false;
    auto api = Direct3DCreate9(D3D_SDK_VERSION);
    IDirect3DDevice9 *device = nullptr;
    bool ok = false;
    if (api && SUCCEEDED(createPreviewDevice(api, window, &device, true))) {
        auto render = [&] {
            if (FAILED(device->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff161519, 1, 0)) ||
                FAILED(device->BeginScene()))
                return false;
            bool fit = draw(device);
            return SUCCEEDED(device->EndScene()) && fit;
        };
        ok = render();
        if (ok && testReset) {
            auto params = previewParameters(window);
            device->SetTexture(0, nullptr);
            device->SetStreamSource(0, nullptr, 0, 0);
            device->SetIndices(nullptr);
            ok = SUCCEEDED(device->Reset(&params)) && render();
        }
        ok = ok && capture(device, path);
        device->Release();
    }
    if (api)
        api->Release();
    DestroyWindow(window);
    return ok;
}

int previewFirstSign(IDirect3DDevice9 *, bool (*)(unsigned));
extern "C" int st_check_first_sign(const wchar_t *path, bool (*step)(unsigned)) {
    int result = 0;
    bool ok = checkCapture(path, 568, 256, [&](IDirect3DDevice9 *device) {
        result = previewFirstSign(device, step);
        return result == 1;
    }, true);
    return ok ? 1 : result < 0 ? result : 0;
}

bool previewGrid(IDirect3DDevice9 *, const char *const *, const char *const *);
extern "C" bool st_check_grid(const wchar_t *path, const char *const *original, const char *const *cells) {
    return checkCapture(path, 1272, 700, [&](IDirect3DDevice9 *device) {
        return previewGrid(device, original, cells);
    }, true);
}

bool previewBindings(IDirect3DDevice9 *, const char *, const char *, const char *const *, char *, const unsigned char *);
extern "C" bool st_check_bindings(const wchar_t *path, const char *raw, const char *translated,
                                  const char *const *caps, char *visible, const unsigned char *sheet) {
    return checkCapture(path, 560, 340, [&](IDirect3DDevice9 *device) {
        return previewBindings(device, raw, translated, caps, visible, sheet);
    }, true);
}

bool previewPage(IDirect3DDevice9 *, const char *const *, const char *const *, bool);
extern "C" bool st_check_page(const wchar_t *path, const char *const *source, const char *const *visible,
                              bool fractional) {
    return checkCapture(path, 1272, 720, [&](IDirect3DDevice9 *device) {
        return previewPage(device, source, visible, fractional);
    }, true);
}

bool previewUnicode(IDirect3DDevice9 *);
extern "C" bool st_check_unicode_surface(const wchar_t *path) {
    return checkCapture(path, 1024, 540, previewUnicode, true);
}

bool previewList(IDirect3DDevice9 *, const char *const *, bool);
extern "C" bool st_check_list(const char *const *cells, const wchar_t *path, bool whole) {
    return checkCapture(path, 442, 346, [&](IDirect3DDevice9 *device) {
        D3DRECT selection{11, 11, 426, 29};
        return SUCCEEDED(device->Clear(1, &selection, D3DCLEAR_TARGET, 0xff450b10, 1, 0))
            && previewList(device, cells, whole);
    });
}

extern "C" bool st_check_chat(const Message *messages, unsigned count, const wchar_t *path) {
    Frame frame;
    if (!count || count > frame.entries.size())
        return false;
    for (unsigned i = 0; i < count; ++i) {
        for (unsigned j = 0; j < messages[i].count; ++j) {
            const auto &run = messages[i].runs[j];
            frame.entries[i].parts.push_back({run.color, std::wstring(run.text, run.len)});
        }
    }
    bool ok = checkCapture(path, 780, 66 + 20 * count, [&](IDirect3DDevice9 *device) {
        Hit hover{};
        return previewChat(device, frame, {-1, -1}, false, hover);
    });
    releasePreview();
    return ok;
}

static HRESULT resetPreview(IDirect3DDevice9 *d, HWND window) {
    releasePreview();
    lostUi();
    // This device belongs entirely to the fixture. Drop the last submitted
    // bindings as well as the renderer's references before the reset.
    if (SUCCEEDED(d->TestCooperativeLevel())) {
        d->SetTexture(0, nullptr);
        d->SetStreamSource(0, nullptr, 0, 0);
        d->SetIndices(nullptr);
    }
    auto params = previewParameters(window);
    return d->Reset(&params);
}

static bool validAtlas() {
    auto &atlas = *ImGui::GetIO().Fonts;
    if (!atlas.TexID || !atlas.TexPixelsAlpha8 || atlas.TexPixelsRGBA32)
        return false;
    for (const auto &input : atlas.ConfigData)
        if (input.FontData || input.FontDataSize)
            return false;
    ImVec2 offset, size, border[2], fill[2];
    return atlas.GetMouseCursorTexData(ImGuiMouseCursor_Arrow, &offset, &size, border, fill);
}

// A post-upload check alone misses a temporary RGBA allocation freed in
// the same frame. Measure ImGui allocations during recovery, without
// injecting a null pointer into the third-party allocator.
struct FontResetProbe {
    ImGuiMemAllocFunc allocate;
    ImGuiMemFreeFunc release;
    void *user;
    size_t largest = 0;
    FontResetProbe() {
        ImGui::GetAllocatorFunctions(&allocate, &release, &user);
        ImGui::SetAllocatorFunctions([](size_t size, void *data) {
            auto &probe = *static_cast<FontResetProbe *>(data);
            probe.largest = std::max(probe.largest, size);
            return probe.allocate(size, probe.user);
        }, [](void *ptr, void *data) {
            auto &probe = *static_cast<FontResetProbe *>(data);
            probe.release(ptr, probe.user);
        }, this);
    }
    ~FontResetProbe() { ImGui::SetAllocatorFunctions(allocate, release, user); }
};

namespace {
#include "routes.h"
int previewRoute(const char *from, const char *to) {
    for (int i = 1; i < IM_ARRAYSIZE(routes); ++i)
        if (!strcmp(codes[routes[i].src], from) && !strcmp(codes[routes[i].dst], to))
            return i;
    return 0;
}
}

static int checkUiFonts(IDirect3DDevice9 *d, HWND window, Frame frame, const wchar_t *image) {
    Hit row{{44, 44, 250, 64}, 0};
    auto &item = frame.entries[0];
    auto draw = [&](bool failFontLock = false) {
        if (FAILED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0)) || FAILED(d->BeginScene()))
            return false;
        renderUi(d, frame, &row, false, true, 58, failFontLock);
        return SUCCEEDED(d->EndScene()) && previewLateFrame() && validAtlas();
    };
    auto has = [](ImWchar c) { return ImGui::GetIO().Fonts->Fonts[0]->FindGlyphNoFallback(c) != nullptr; };
    item.original = "Hello";
    item.source = {{0xffffff, item.original}};
    if (!draw() || has(L'한') || has(L'中') || has(L'ש') || has(L'س') || !has(L'Ж'))
        return -__LINE__;
    const auto &atlas = *ImGui::GetIO().Fonts;
    if (atlas.TexWidth * atlas.TexHeight > 1024 * 512)
        return -__LINE__;
    const auto *mask = atlas.TexPixelsAlpha8;
    for (int cycle = 0; cycle < 4; ++cycle) {
        if (FAILED(resetPreview(d, window)) || atlas.TexID)
            return -__LINE__;
        FontResetProbe probe;
        if (!draw() || atlas.TexPixelsAlpha8 != mask ||
            probe.largest >= size_t(atlas.TexWidth) * atlas.TexHeight * 4)
            return -__LINE__;
    }
    item.original = "Č Ж שלום سلام 中 한";
    item.source = {{0xffff00, item.original}};
    {
        FontResetProbe probe;
        if (!draw() || !has(L'Č') || !has(L'ש') || !has(L'س') || !has(L'中') || has(L'文') ||
            probe.largest >= 1024 * 1024)
            return -__LINE__;
    }
    const bool korean = has(L'한');
    if (has(L'국') || !capture(d, image))
        return -__LINE__;

    // Selecting a route must not preload a whole script. Exercise a new
    // visible character, a failed upload, and recovery with the same mask.
    frame.mode = previewRoute("EN", "ZH");
    if (!frame.mode || !draw() || !has(L'中') || has(L'文'))
        return -__LINE__;
    item.original = "中文";
    item.source = {{0xffffff, item.original}};
    if (!draw() || !has(L'文') || !has(L'中') || atlas.TexWidth * atlas.TexHeight > 1024 * 512 ||
        FAILED(resetPreview(d, window)))
        return -__LINE__;
    mask = atlas.TexPixelsAlpha8;
    if (draw(true) || previewLateFrame() || ImGui::GetIO().Fonts->TexID)
        return -__LINE__;
    if (!draw() || !has(L'中') || !has(L'文') || atlas.TexPixelsAlpha8 != mask)
        return -__LINE__;
    frame.mode = previewRoute("KO", "EN");
    item.original = "한";
    item.source = {{0xffffff, item.original}};
    if (!frame.mode || !draw() || has(L'中') || has(L'국') || (korean && !has(L'한')))
        return -__LINE__;
    item.original = "한국";
    item.source = {{0xffffff, item.original}};
    if (!draw() || (korean && !has(L'국')) || atlas.TexWidth * atlas.TexHeight > 1024 * 512)
        return -__LINE__;
    frame.mode = previewRoute("EN", "RU");
    item.original = "Hello";
    item.source = {{0xffffff, item.original}};
    hint = {"文 한", 2, 41, 169, 424, GetTickCount64() - 380};
    const bool draft = draw() && has(L'文') && !has(L'中') && (!korean || has(L'한'));
    hint = {};
    if (!draft)
        return -__LINE__;
    if (!frame.mode || !draw() || has(L'한') || has(L'中') || has(L'ש') || has(L'س'))
        return -__LINE__;
    return 1;
}

// Use a real render target at each test size without moving the client window.
static int panelCapture(IDirect3DDevice9 *d, const Frame &f, int check, const wchar_t *image) {
    IDirect3DSurface9 *previous = nullptr, *target = nullptr;
    Frame sample = f;
    // Both the sample dictionary and cache statistics use an isolated profile.
    sample.profile = 0;
    sample.status = 0;
    const bool compact = check == 64;
    const bool shortPanel = check == 62 || check == 63 || check == 65 || check == 66 || check == 68 ||
                            check == 73 || check == 74 || check == 75 || (check>=76 && check<=78);
    const unsigned width = compact ? 448 : shortPanel ? 680 : 740;
    const unsigned height = compact ? 360 : shortPanel ? 442 : 674;
    if (FAILED(d->GetRenderTarget(0, &previous))) return -__LINE__;
    bool ok = SUCCEEDED(d->CreateRenderTarget(width, height, D3DFMT_X8R8G8B8,
                                               D3DMULTISAMPLE_NONE, 0, FALSE, &target, nullptr)) &&
              SUCCEEDED(d->SetRenderTarget(0, target));
    for (int i = 0; ok && i < 6; ++i) {
        ok = SUCCEEDED(d->Clear(0,nullptr,D3DCLEAR_TARGET,0xff293949,1,0)) && SUCCEEDED(d->BeginScene());
        if (ok) {
            bool shown = renderUi(d, sample, nullptr, false, true, check, false, target);
            ok = SUCCEEDED(d->EndScene()) && previewLateFrame() && (i < 5 || shown);
        }
    }
    ok = ok && capture(d, image);
    if (FAILED(d->SetRenderTarget(0, previous))) ok = false;
    previous->Release();
    if (target) target->Release();
    return ok ? 1 : -__LINE__;
}

extern "C" int st_demo(HWND window, int check, const wchar_t *image) {
    if (check == 50) {
        int result = 0;
        bool ok = checkCapture(image, 576, 364, [&](IDirect3DDevice9 *device) {
            result = previewMaterials(device);
            return result > 0;
        }, true);
        return ok ? 1 : result < 0 ? result : -__LINE__;
    }
    static IDirect3D9 *api = nullptr;
    static IDirect3DDevice9 *d = nullptr;
    static bool down = false;
    bool first = !d;
    if (first) {
        api = Direct3DCreate9(D3D_SDK_VERSION);
        if (!api)
            return check ? -__LINE__ : 0;
        const HRESULT created = createPreviewDevice(api, window, &d, check != 0);
        if (FAILED(created)) {
            api->Release();
            api = nullptr;
            return check ? created : 0;
        }
    }
    auto f = current();
    if (!f)
        return check ? -__LINE__ : 0;
    if ((check >= 60 && check <= 71) || (check >= 73 && check <= 78))
        return panelCapture(d, *f, check, image);
    if (check == 58)
        return checkUiFonts(d, window, *f, image);
    if (check == 59) {
        hint = {"/duda ¿Dónde está la autoescuela?", 2, 41, 169, 360, GetTickCount64() - 500};
        hint.encodingError = true;
    }
    if (check == 72) {
        hint = {"¿Puedo pagar con tarjeta?", 2, 148, 194, 458, GetTickCount64() - 500, true};
        hint.panel = {130,120,624,280};
    }
    if (check == 11 || check == 13) {
        auto sample = std::make_shared<Frame>(*f);
        sample->mode = previewRoute("EN", check == 11 ? "SR" : "ZH");
        if (!sample->mode)
            return -__LINE__;
        f = sample;
    }
    if (check == 55) {
        if (FAILED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0)) ||
            FAILED(d->BeginScene()))
            return -__LINE__;
        Hit hover{};
        bool ok = previewChat(d, *f, {-1, -1}, false, hover);
        return SUCCEEDED(d->EndScene()) && ok && capture(d, image) ? 1 : -__LINE__;
    }
    if (check == 2 || d->TestCooperativeLevel() == D3DERR_DEVICENOTRESET) {
        const HRESULT reset = resetPreview(d, window);
        if (FAILED(reset))
            return check ? reset : 0;
    }
    bindChatKeys(window);
    bool result = false;
    const bool tip = (check >= 18 && check <= 35) || check == 51 || check == 52;
    const bool locale = check >= 47 && check <= 49;
    const bool menuInput = check == 7 || check == 11 || check == 13 || check == 16 || check == 36 || check == 47;
    const bool switches = check == 53 || check == 54;
    const int passes = check == 79 ? 17 : check == 54 ? 22 : check == 40 ? 40 : check == 41 ? 24 : check == 46 ? 21 :
                       (tip || check == 53) ? 9 : menuInput ? 14 : check ? 3 : 1;
    RECT dragOrigin{};
    for (int pass = 0; pass < passes; ++pass) {
        const bool partialUpload = check == 1 && pass == 1;
        if ((check == 2 && pass > 0) || partialUpload) {
            const HRESULT reset = resetPreview(d, window);
            if (FAILED(reset))
                return reset;
        }
        if (FAILED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0)))
            return check ? -__LINE__ : 1;
        if (FAILED(d->BeginScene()))
            return check ? -__LINE__ : 0;
        // Case 17 measures one frame submission without preflight or capture.
        if (check && check != 17 && !tip && !switches && !testChatFont(d, *f)) {
            d->EndScene();
            return check ? -__LINE__ : 0;
        }
        if (check && check != 17 && FAILED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0))) {
            d->EndScene();
            return -__LINE__;
        }
        Hit hovered{};
        if (!check || check==1 || check==14 || check==15 || check==17){
            POINT mouse{};
            GetCursorPos(&mouse);
            ScreenToClient(window,&mouse);
            if(!previewChat(d,*f,mouse,check==1 || check==14,hovered)){
                d->EndScene();
                return check ? -__LINE__ : 0;
            }
        }
        bool pressed = GetForegroundWindow() == window && (GetAsyncKeyState(VK_CONTROL) & 0x8000) &&
                       (GetAsyncKeyState(VK_MENU) & 0x8000) && (GetAsyncKeyState('T') & 0x8000);
        const bool presentProbe = check == 36 && (pass == 3 || pass == 6 || pass == 11);
        result =
            renderUi(d, *f, hovered.slot<100 ? &hovered : nullptr, (check == 2 && pass == 0) || (!check && (first || (pressed && !down))),
                     true, check, partialUpload, nullptr, presentProbe);
        down = pressed;
        if(check==1){
            D3DRECT input{44,110,730,139};
            d->Clear(1,&input,D3DCLEAR_TARGET,0xff484853,1,0);
        }
        if (check==72) {
            // The preview must leave the entire late client panel unobstructed.
            D3DRECT dialog{130,120,624,280};
            d->Clear(1,&dialog,D3DCLEAR_TARGET,0xff18191c,1,0);
        }
        if (check == 36) {
            if ((pass == 2 || pass == 5) && !endCachedScene(d)) return -__LINE__;
            if (pass == 9) {
                // Miss two consecutive screen callbacks. Each replacement frame
                // must draw immediately and the next regular frame must recover.
                for (int i = 0; i < 2; ++i) {
                    if (!endCachedScene(d) ||
                        FAILED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0)))
                        return -__LINE__;
                    if (!renderUi(d, *f, nullptr, false, true, check)) return -__LINE__;
                }
            }
        }
        d->EndScene();
        if (presentProbe) {
            // A replacement chat may draw one more full-screen scene. Neither
            // EndScene may consume the menu or leave it at the old coordinates.
            RECT before{};
            if (previewLateFrame() || !menuBounds(d, before) || !IsRectEmpty(&before) ||
                FAILED(d->BeginScene()) ||
                FAILED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0)) ||
                FAILED(d->EndScene()) || previewLateFrame()) return -__LINE__;
            if (pass == 11) {
                if (FAILED(d->Present(nullptr, nullptr, nullptr, nullptr)) || !previewLateFrame())
                    return -__LINE__;
                continue;
            }
            // Inspect the same callback before presentation discards the buffer.
            if (pass == 6) {
                if (FAILED(d->BeginScene()) || !endCachedScene(d, true)) return -__LINE__;
            } else {
                drawUiBeforePresent(d);
            }
        }
        if (check == 36 && pass >= 2) {
            RECT bounds{};
            if (previewLateFrame() == (pass == 9) || !menuBounds(d, bounds) || IsRectEmpty(&bounds))
                return -__LINE__;
            if (pass == 2) dragOrigin = bounds;
            RECT expected = dragOrigin;
            const int step = std::min(pass - 2, 5);
            OffsetRect(&expected, 10 * step, 7 * step);
            if (!EqualRect(&expected, &bounds)) return -__LINE__;
        }
        if (check == 79 && ((pass == 13 && (!result || !capture(d, image))) ||
                            (pass == 16 && !result)))
            return -__LINE__;
        if (switches) {
            // Observe the real settings mailbox without consuming the session's action.
            unsigned expected = check == 53 || pass < 4 ? 0 : pass < 9 ? 4931 : pass < 14 ? 4935 : 4943;
            if (!preview_setting(f->profile, expected)) {
                capture(d, image);
                return -5300 - pass;
            }
        }
        if ((check == 1 || check == 2 || check == 4 || check == 72) && previewLateFrame() == partialUpload)
            return -__LINE__;
        if ((check == 1 || check == 2) && !partialUpload && !validAtlas())
            return -__LINE__;
    }
    if (check == 4 && (!result || !testEditClick(window)))
        return check ? -__LINE__ : 0;
    if (check == 72) {
        if (IsRectEmpty(&editButton) || editButton.top <= hint.panel.bottom) return -__LINE__;
        hint = {};
    }
    if (check == 59) {
        hint = {};
        if (IsRectEmpty(&editButton)) return -__LINE__;
    }
    if (check == 56) {
        const bool full = hint.state == 2 && hint.text == testedCommand && !IsRectEmpty(&editButton);
        hint = {};
        if (!full) return -__LINE__;
    }
    if ((tip || switches) && !result) {
        capture(d, image);
        return -__LINE__;
    }
    if ((menuInput || locale || check == 14 || check == 15 || check == 46 || check == 40) && !result)
        return check ? -__LINE__ : 0;
    if (check == 79)
        return 1;
    if (check == 17)
        return result && SUCCEEDED(d->Present(nullptr, nullptr, nullptr, nullptr)) ? 1 : -__LINE__;
    if (check)
        return capture(d, image);
    d->Present(nullptr, nullptr, nullptr, nullptr);
    return 1;
}
