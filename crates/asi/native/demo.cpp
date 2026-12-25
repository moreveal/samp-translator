#include "input.h"
#include <cstdio>

bool testChatFont(IDirect3DDevice9 *, const Frame &);

static bool capture(IDirect3DDevice9 *dev, const wchar_t *name) {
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
            FILE *file = nullptr;
            if (!_wfopen_s(&file, name, L"wb")) {
                BITMAPFILEHEADER head{0x4d42, 54 + info.Width * info.Height * 4, 0, 0, 54};
                BITMAPINFOHEADER shape{40, LONG(info.Width), -LONG(info.Height), 1, 32, BI_RGB};
                fwrite(&head, 14, 1, file);
                fwrite(&shape, 40, 1, file);
                for (unsigned y = 0; y < info.Height; y++)
                    fwrite((char *)data.pBits + y * data.Pitch, 4, info.Width, file);
                ok = fclose(file) == 0;
            }
            dst->UnlockRect();
        }
        dst->Release();
    }
    src->Release();
    return ok;
}
extern "C" int st_demo(HWND window, int check, const wchar_t *image) {
    static IDirect3D9 *api = nullptr;
    static IDirect3DDevice9 *d = nullptr;
    static D3DPRESENT_PARAMETERS params{};
    static bool down = false;
    bool first = !d;
    if (first) {
        api = Direct3DCreate9(D3D_SDK_VERSION);
        if (!api)
            return check ? -__LINE__ : 0;
        params.Windowed = TRUE;
        params.SwapEffect = D3DSWAPEFFECT_DISCARD;
        params.hDeviceWindow = window;
        params.BackBufferFormat = D3DFMT_X8R8G8B8;
        params.PresentationInterval = D3DPRESENT_INTERVAL_IMMEDIATE;
        if (FAILED(api->CreateDevice(D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, window,
                                     D3DCREATE_SOFTWARE_VERTEXPROCESSING, &params, &d)))
            return check ? -__LINE__ : 0;
    }
    auto f = current();
    if (!f)
        return check ? -__LINE__ : 0;
    if (check == 2 || check == 8) {
        lostUi();
        if (FAILED(d->Reset(&params)))
            return check ? -__LINE__ : 0;
    }
    if (d->TestCooperativeLevel() == D3DERR_DEVICENOTRESET) {
        lostUi();
        d->Reset(&params);
    }
    bindChatKeys(window);
    bool result = false;
    for (int pass = 0; pass < (check == 7 ? 14 : check ? 3 : 1); ++pass) {
        if (check == 2 && pass > 0) {
            lostUi();
            if (FAILED(d->Reset(&params))) return check ? -__LINE__ : 0;
        }
        if (FAILED(d->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff293949, 1, 0)))
            return check ? -__LINE__ : 1;
        if (FAILED(d->BeginScene()))
            return check ? -__LINE__ : 0;
        if (check && !testChatFont(d, *f)) {
            d->EndScene();
            return check ? -__LINE__ : 0;
        }
        bool pressed = GetForegroundWindow() == window && (GetAsyncKeyState(VK_CONTROL) & 0x8000) &&
                       (GetAsyncKeyState(VK_MENU) & 0x8000) && (GetAsyncKeyState('T') & 0x8000);
        result =
            renderUi(d, *f, nullptr, (check == 2 && pass == 0) || (!check && (first || (pressed && !down))),
                     true, check);
        down = pressed;
        d->EndScene();
    }
    if (check == 4 && (!result || !testEditClick(window)))
        return check ? -__LINE__ : 0;
    if (check == 7 && !result)
        return check ? -__LINE__ : 0;
    if (check)
        return capture(d, image);
    d->Present(nullptr, nullptr, nullptr, nullptr);
    return 1;
}
