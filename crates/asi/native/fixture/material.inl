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

// Use a real server-page snapshot and the production queue. Only the time of
// the worker's final answer is controlled. Check the texture before any pump.
int previewFirstSign(IDirect3DDevice9 *device, bool (*step)(unsigned)) {
    using namespace material_fixture;
    constexpr char bytes[] = "\xc2\xee\xea\xe7\xe0\xeb";
    constexpr char first[] = u8"Вокзал", finalText[] = u8"车站";
    if (!step(0)) return -__LINE__;
    Scene scene{device};
    if (!scene.type.ready(device, -20) || !(scene.original = scene.texture(L"Native")) ||
        !(scene.next = scene.texture(L"Next")))
        return -__LINE__;
    Sign sign(scene.original, scene.next);
    sign.put(0x10cb + 4 * index, bytes);
    struct Guard : material_text::Store {
        ~Guard() { reset(); }
    } cache{};
    auto epoch = material_epoch();
    bool original = false;
    auto select = [&] {
        original = false;
        return cache.select(sign.data.data(), scene.next, epoch, nullptr, device, &original);
    };
    auto pump = [&] {
        cache.pump(epoch, &scene, reinterpret_cast<material_text::Create>(create), material_translate, device);
    };
    auto matches = [](IDirect3DTexture9 *image, const char *utf8, unsigned width, unsigned height,
                      unsigned size, unsigned color, unsigned bg) {
        std::vector<uint32_t> expected(width * height);
        if (!image || !sur::sur_material(utf8, unsigned(strlen(utf8)), width, height, size, 1, color, bg,
                                         expected.data(), width * height)) return false;
        D3DSURFACE_DESC info{};
        D3DLOCKED_RECT lock{};
        if (FAILED(image->GetLevelDesc(0, &info)) || info.Width != width || info.Height != height ||
            FAILED(image->LockRect(0, &lock, nullptr, D3DLOCK_READONLY))) return false;
        bool equal = true;
        for (unsigned y = 0; y < height; ++y)
            equal &= !memcmp(static_cast<BYTE *>(lock.pBits) + y * lock.Pitch,
                             expected.data() + y * width, width * 4);
        return SUCCEEDED(image->UnlockRect(0)) && equal;
    };
    auto start = select();
    if (!original || !start) return -__LINE__;
    if (!matches(start, first, 256, 64, 22, ink, paper)) return -__LINE__;
    if (!scene.row(16, L"First bind", start)) return -__LINE__;
    for (unsigned i = 0; i < 12; ++i) {
        pump();
        if (select() != start || !original || cache.bytes != 256 * 64 * 4) return -__LINE__;
    }
    if (!matches(start, first, 256, 64, 22, ink, paper) || !scene.row(96, L"Waiting for the model", start)) return -__LINE__;
    if (!step(1)) return -__LINE__;
    pump();
    auto done = select();
    if (original || !done) return -__LINE__;
    if (!matches(done, finalText, 256, 64, 22, ink, paper)) return -__LINE__;
    if (cache.bytes != 256 * 64 * 4 || !scene.row(176, L"Translation ready", done)) return -__LINE__;
    sign.put(0x10cb + 4 * index, "A new ASCII sign");
    if (select() || scene.creations || !step(0)) return -__LINE__;
    // Replay the exact 512-square object, type size and ARGB values of the R5 scene.
    epoch = material_epoch();
    sign.put(0x10cb + 4 * index, bytes);
    sign.put(0x3e5 + offset, BYTE(140));
    sign.put(0x427 + offset, BYTE(44));
    sign.put(0x429 + offset, 0xfff9ebcdu);
    sign.put(0x42d + offset, 0xff16233cu);
    start = select();
    if (!original || !matches(start, first, 512, 512, 44, 0xfff9ebcd, 0xff16233c)) return -__LINE__;
    pump();
    // Two scheduler ticks without a material sample are not two draws.
    // The second tick must skip this out-of-view sign, even with an answer.
    if (!step(1)) return -__LINE__;
    pump();
    if (select() != start || !original || cache.bytes != 512 * 512 * 4) return -__LINE__;
    pump();
    done = select();
    if (original || !done) return -__LINE__;
    if (!matches(done, finalText, 512, 512, 44, 0xfff9ebcd, 0xff16233c)) return -__LINE__;
    if (cache.bytes != 512 * 512 * 4 || !step(0)) return -__LINE__;
    // An unavailable upload device must never discard readable source ink.
    epoch = material_epoch();
    start = select();
    if (!original || !start) return -__LINE__;
    pump();
    if (select() != start || !original || !step(1)) return -__LINE__;
    cache.pump(epoch, &scene, reinterpret_cast<material_text::Create>(create), material_translate, nullptr);
    if (select() != start || !original || cache.bytes != 512 * 512 * 4) return -__LINE__;
    if (!matches(start, first, 512, 512, 44, 0xfff9ebcd, 0xff16233c) || !step(2)) return -__LINE__;
    epoch = material_epoch();
    return !epoch && !select() && !cache.bytes ? 1 : -__LINE__;
}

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
