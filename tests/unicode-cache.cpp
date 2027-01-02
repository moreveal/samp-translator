// Optional Win32 check on the packaged ASI in a disposable process.
// No GTA client, client image, UI or private Translator entry point is used.
#define NOMINMAX
#include "engine.h"
#include "unicode-captions.h"
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <thread>
#include <vector>

using Clock = std::chrono::steady_clock;
static_assert(sizeof(void *) == 4);

int wmain(int argc, wchar_t **argv) {
    if (argc < 3 || !SetEnvironmentVariableW(L"LOCALAPPDATA", argv[2])) return 1;
    auto module = LoadLibraryW(argv[1]);
    if (!module) return 2;
    auto prepare = reinterpret_cast<decltype(&sur::sur_prepare)>(GetProcAddress(module, "sur_prepare"));
    auto ready = reinterpret_cast<decltype(&sur::sur_ready)>(GetProcAddress(module, "sur_ready"));
    auto raster = reinterpret_cast<decltype(&sur::sur_raster)>(GetProcAddress(module, "sur_raster"));
    auto material = reinterpret_cast<decltype(&sur::sur_material)>(GetProcAddress(module, "sur_material"));
    auto release = reinterpret_cast<decltype(&sur::sur_release)>(GetProcAddress(module, "sur_release"));
    if (!prepare || !ready || !raster || !material || !release || ready()) return 3;
    auto run = [&](const char *s, unsigned client) {
        sur::Paint style{};
        style.client = client;
        style.sx = .78f;
        style.sy = 1.37f;
        style.color = 0xffeff8ff;
        sur::Result image{};
        std::vector<uint32_t> result;
        if (raster(s, unsigned(strlen(s)), &style, &image) == 1) {
            if (image.token && image.pixels && image.w > 0 && image.h > 0)
                result.assign(image.pixels, image.pixels + size_t(image.w) * image.h);
            release(image.token);
        }
        return result;
    };
    // Check the actual PE export, including the case where the external
    // archive has never been opened. Use a non-white color to catch tinting
    // or a red/blue swap as well as a mismatched sheet opacity.
    auto heading = [&](unsigned role, const char *text, unsigned ink) {
        sur::Paint style{};
        style.role = role;
        style.sx = 2.4f;
        style.sy = 3.95f;
        style.color = ink;
        style.align = 1;
        style.multiline = 1;
        style.wrap = 1024.f;
        sur::Result image{};
        std::vector<uint32_t> result;
        if (raster(text, unsigned(strlen(text)), &style, &image) == 1) {
            if (image.token && image.pixels && image.lines == 1 && image.w > 0 && image.h > 0)
                result.assign(image.pixels, image.pixels + size_t(image.w) * image.h);
            release(image.token);
        }
        return result;
    };
    constexpr unsigned ink = 0xffc5835a;
    constexpr char translated[] = u8"Напитки";
    std::array<std::vector<uint32_t>, 4> titles;
    for (unsigned role = 0; role < titles.size(); ++role) {
        for (auto *sample : {"Bebidas", translated, u8"Café 42"}) {
            auto pixels = heading(role, sample, ink);
            if (std::count(pixels.begin(), pixels.end(), ink) < 32)
                return 9;
        }
        titles[role] = heading(role, translated, ink);
        if (heading(role, u8"é", ink) != heading(role, u8"e\u0301", ink))
            return 10;
        for (unsigned prior = 0; prior < role; ++prior)
            if (titles[prior] == titles[role]) return 11;
    }
    constexpr char original[] = "Station ~g~42";
    constexpr char mixed[] = u8"Вокзал ~g~车站";
    const auto reference = run(original, 0);
    if (reference.empty() || !run(mixed, 0).empty() || !run(u8"车站", 1).empty()) return 4;
    std::vector<uint32_t> sign(256 * 64, 0x13572468);
    auto drawSign = [&] {
        constexpr char label[] = u8"车站";
        return material(label, sizeof(label) - 1, 256, 64, 32, 1, 0xffffffff, 0, sign.data(), unsigned(sign.size()));
    };
    if (drawSign() || std::any_of(sign.begin(), sign.end(), [](auto c) { return c != 0x13572468; })) return 5;
    std::atomic<bool> done{};
    bool success = false;
    auto t = Clock::now();
    std::thread worker([&] { success = prepare(); done = true; });
    unsigned frames = 0;
    bool same = true;
    do {
        same &= run(original, 0) == reference;
        ++frames;
        Sleep(8);
    } while (!done);
    worker.join();
    if (!success || !ready() || !same || !prepare() || run(original, 0) != reference) return 6;
    if (run(mixed, 0).empty() || run(u8"سلام {F4CC00}车站 👩‍🚀", 1).empty() || !drawSign()) return 7;
    if (std::none_of(sign.begin(), sign.end(), [](auto c) { return c >> 24; })) return 8;
    for (unsigned role = 0; role < titles.size(); ++role)
        if (titles[role] != heading(role, translated, ink)) return 12;
    std::puts("Four distinct GTA roles, twelve live color samples and identical lettering after activation");
    auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(Clock::now() - t).count();
    std::printf("Verified stock ink across %u draws during %lld ms, then mixed GTA, chat and sign ink\n",
                frames, static_cast<long long>(ms));
    for (int i = 3; i < argc; ++i)
        if (!page_test::check(argv[i], raster, release)) return 13;
    return 0;
}
