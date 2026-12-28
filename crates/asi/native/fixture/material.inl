// Simulate the client slots and a delayed worker. Texture selection, caching,
// fit checks and teardown use the game adapter on a real preview DX9 device.
namespace material_fixture {
constexpr DWORD ink = 0xfff4efff, paper = 0xff4c3978;
constexpr char source[] = "Gare centrale", translated[] = "Central station";
constexpr unsigned index = 15, offset = 215 * index;
struct Sign {
    std::array<unsigned char, 0x1194> data{};
    template <class T> void put(size_t at, T value) {
        memcpy(data.data() + at, &value, sizeof(value));
    }
    Sign(IDirect3DTexture9 *native, IDirect3DTexture9 *background) {
        put(0x217 + 4 * index, this);
        put(0x2db + 4 * index, 2u);
        put(0x31b + 4 * index, 1u);
        put(0x35c + offset, (BYTE)index);
        put(0x3e5 + offset, (BYTE)80);
        memcpy(data.data() + 0x3e6 + offset, "Arial", 6);
        put(0x427 + offset, (BYTE)22);
        put(0x428 + offset, (BYTE)1);
        put(0x429 + offset, ink);
        put(0x42d + offset, paper);
        put(0x431 + offset, (BYTE)1);
        put(0x10cb + 4 * index, source);
        put(0x110b + 4 * index, background);
        put(0x114b + 4 * index, native);
        put(0x118b, 1u);
    }
};

struct Scene {
    IDirect3DDevice9 *device;
    PreviewFonts type;
    IDirect3DTexture9 *original = nullptr, *next = nullptr;
    unsigned creations = 0;
    ~Scene() {
        if (original) original->Release();
        if (next) next->Release();
        type.reset();
    }

    IDirect3DTexture9 *texture(const wchar_t *text) {
        IDirect3DSurface9 *previous = nullptr, *target = nullptr;
        IDirect3DTexture9 *image = nullptr;
        RECT box{0, 0, 256, 64};
        bool ok = SUCCEEDED(device->GetRenderTarget(0, &previous)) &&
            SUCCEEDED(device->CreateTexture(256, 64, 1, D3DUSAGE_RENDERTARGET, D3DFMT_A8R8G8B8,
                                            D3DPOOL_DEFAULT, &image, nullptr)) &&
            SUCCEEDED(image->GetSurfaceLevel(0, &target)) && SUCCEEDED(device->SetRenderTarget(0, target)) &&
            SUCCEEDED(device->Clear(0, nullptr, D3DCLEAR_TARGET, paper, 1, 0)) &&
            wide(type.font)(type.font, nullptr, text, -1, &box, DT_CENTER | DT_VCENTER | DT_SINGLELINE, ink);
        if (previous) {
            ok = SUCCEEDED(device->SetRenderTarget(0, previous)) && ok;
            previous->Release();
        }
        if (target) target->Release();
        if (!ok && image) image->Release();
        return ok ? image : nullptr;
    }

    bool row(int y, const wchar_t *label, IDirect3DTexture9 *image) {
        auto table = *static_cast<void ***>(type.batch);
        auto begin = reinterpret_cast<HRESULT(WINAPI *)(void *, DWORD)>(table[8]);
        auto draw = reinterpret_cast<HRESULT(WINAPI *)(void *, IDirect3DTexture9 *, const RECT *,
                                                       const float *, const float *, DWORD)>(table[9]);
        auto end = reinterpret_cast<HRESULT(WINAPI *)(void *)>(table[11]);
        RECT box{32, y, 276, y + 64};
        float pos[] = {288, float(y), 0};
        // The text texture is opaque. Ignore the alpha channel written by the font sprite.
        if (FAILED(begin(type.batch, 0)))
            return false;
        bool ok = SUCCEEDED(draw(type.batch, image, nullptr, nullptr, pos, 0xffffffff));
        return SUCCEEDED(end(type.batch)) && ok &&
            wide(type.font)(type.font, nullptr, label, -1, &box, DT_VCENTER | DT_SINGLELINE, ink);
    }
};

IDirect3DTexture9 *__fastcall create(void *manager, void *, const char *text, const char *font,
        unsigned char size, int width, int height, DWORD color, DWORD bg, bool bold, unsigned char align) {
    auto &scene = *static_cast<Scene *>(manager);
    ++scene.creations;
    if (strcmp(text, translated) || strcmp(font, "Arial") || size != 22 || width != 256 ||
        height != 64 || color != ink || bg != paper || !bold || align != 1)
        return nullptr;
    return scene.texture(L"Central station");
}

unsigned answer(const char *text, unsigned count, char *out, unsigned cap, unsigned color) {
    if (count != sizeof(source) - 1 || memcmp(text, source, count) ||
        color != (ink & 0xffffff) || cap < sizeof(translated))
        return 0;
    memcpy(out, translated, sizeof(translated));
    return sizeof(translated) - 1;
}
} // namespace material_fixture

int previewMaterials(IDirect3DDevice9 *device) {
    using namespace material_fixture;
    Scene scene{device};
    if (!scene.type.ready(device, -22) || !(scene.original = scene.texture(L"Gare centrale")) ||
        !(scene.next = scene.texture(L"Sortie")))
        return -__LINE__;
    auto background = scene.next;
    Sign sign(scene.original, background);
    struct FixtureStore : material_text::Store {
        ~FixtureStore() { reset(); }
    } cache{};
    auto select = [&](unsigned epoch = 1) { return cache.select(sign.data.data(), background, epoch); };
    auto createTexture = reinterpret_cast<material_text::Create>(create);
    auto pending = [](const char *, unsigned, char *, unsigned, unsigned) -> unsigned { return 0; };
    material_text::PresentCadence cadence;
    if (!cadence.usePool(99))
        return -__LINE__;
    if (select() || cache.select(sign.data.data(), scene.original, 1))
        return -__LINE__;
    cadence.record(100);
    cache.pump(1, &scene, createTexture, pending);
    if (select() || scene.creations || !scene.row(24, L"Waiting for translation", scene.original))
        return -__LINE__;
    // The answer arrives on a later presentation without another construction pass.
    if (cadence.usePool(116) || !cadence.usePool(350))
        return -__LINE__;
    cadence.record(116);
    cache.pump(1, &scene, createTexture, answer);
    auto ready = select();
    if (!ready || ready == scene.original || !scene.row(108, L"Translation ready", ready) ||
        select() != ready || scene.creations != 1 || cache.select(sign.data.data(), scene.original, 1))
        return -__LINE__;
    sign.put(0x2db + 4 * index, 1u);
    if (select()) return -__LINE__;
    sign.put(0x2db + 4 * index, 2u);
    sign.put(0x110b, background);
    if (select()) return -__LINE__;
    sign.put(0x110b, 0u);
    sign.put(0x431 + offset, (BYTE)2);
    if (select()) return -__LINE__;
    sign.put(0x431 + offset, (BYTE)1);
    // Keep the translated entry live while this same slot changes content.
    sign.put(0x10cb + 4 * index, "Sortie");
    sign.put(0x114b + 4 * index, scene.next);
    if (select() || !scene.row(276, L"Object slot reused", scene.next))
        return -__LINE__;
    sign.put(0x10cb + 4 * index, source);
    sign.put(0x114b + 4 * index, scene.original);
    if (select() != ready || select(0) || !scene.row(192, L"Translation off", scene.original))
        return -__LINE__;
    if (select()) return -__LINE__;
    cache.pump(1, &scene, createTexture, answer);
    if (!select() || scene.creations != 2) return -__LINE__;
    cache.reset();
    return select() ? -__LINE__ : 1;
}
