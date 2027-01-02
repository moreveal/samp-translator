// Optional PE-level regression for the synthetic pages from gta_page_tests.rs.
// Compare each two-row draw to the separate caption and price at the same origin.
#pragma once
#include "engine.h"
#include <algorithm>
#include <array>
#include <climits>
#include <cstdio>
#include <fstream>
#include <string>
#include <utility>
#include <vector>

namespace page_test {
struct Ink {
    int left{}, top{}, w{}, h{}, firstY{INT_MAX}, lastY{INT_MIN};
    std::vector<unsigned char> channel;

    unsigned sample(int x, int y) const {
        x -= left;
        y -= top;
        return x < 0 || y < 0 || x >= w || y >= h ? 0 : channel[size_t(y) * w + x];
    }
};

inline bool check(const wchar_t *path, decltype(&sur::sur_raster) raster,
                  decltype(&sur::sur_release) release) {
    std::ifstream file(path);
    std::array<std::string, 17> fields;
    for (auto &s : fields)
        if (!std::getline(file, s) || s.empty()) return false;
    std::string extra;
    if (std::getline(file, extra)) return false;
    constexpr std::pair<int, int> sizes[] = {
        {640, 448}, {640, 480}, {720, 1280}, {800, 600}, {960, 540}, {960, 640},
        {1024, 768}, {1080, 1920}, {1279, 719}, {1280, 720}, {1280, 800}, {1280, 1024},
        {1366, 768}, {1440, 900}, {1536, 864}, {1600, 900}, {1680, 1050}, {1728, 930},
        {1920, 1080}, {1920, 1200}, {2560, 1080}, {2560, 1440}, {2560, 1600},
        {3440, 1440}, {3840, 2160},
    };
    float margin = 1e6f;
    unsigned count = 0;
    for (auto [width, height] : sizes) {
        // CFont state for the signed, centered personal TextDraw in the
        // reference screen, including room for the symmetric outline.
        sur::Paint style{};
        style.role = style.align = style.outline = style.hasPalette = 1;
        style.multiline = 3;
        style.color = 0xffe1e1e1;
        style.drop = 0xff000000;
        style.sx = .175f * (width / 640.f);
        style.sy = .745f * (height / 896.f);
        style.edge = -1.f;
        style.dx = width / 640.f;
        style.dy = height / 448.f;
        style.wrap = 60 * style.dx - 2 * style.dx - 4.f;
        auto paint = [&](const std::string &text, unsigned rows, Ink &ink) {
            sur::Result bitmap{};
            if (raster(text.data(), unsigned(text.size()), &style, &bitmap) != 1) return false;
            bool valid = bitmap.lines == rows && bitmap.pixels && bitmap.w > 0 && bitmap.h > 0;
            ink.left = bitmap.left;
            ink.top = bitmap.top;
            ink.w = bitmap.w;
            ink.h = bitmap.h;
            unsigned peak = 0;
            for (int y = 0; valid && y < ink.h; ++y) {
                for (int x = 0; x < ink.w; ++x) {
                    const unsigned pixel = bitmap.pixels[size_t(y) * ink.w + x];
                    if (pixel >> 24) {
                        const int u = x + ink.left;
                        margin = std::min(margin, 121.f * width / 2560 - std::max(-u, u + 1));
                    }
                    const unsigned gray = pixel & 255;
                    if ((pixel & 0xffffff) != gray * 0x010101 || gray > 225) valid = false;
                    if (gray) {
                        peak = std::max(peak, gray);
                        ink.firstY = std::min(ink.firstY, y + ink.top);
                        ink.lastY = std::max(ink.lastY, y + ink.top);
                    }
                    ink.channel.push_back(static_cast<unsigned char>(gray));
                }
            }
            release(bitmap.token);
            return valid && peak > 185 && margin >= 0;
        };
        for (size_t i = 1; i <= 15; ++i) {
            const auto &s = fields[i];
            const auto at = s.find("~n~$");
            if (at == s.npos || !at) return false;
            Ink both, label, price;
            // Keep the explicit separator for native centering. Only an
            // empty leading row advances the next row's baseline.
            if (!paint(s, 2, both) || !paint(s.substr(0, at) + "~n~ ", 1, label) ||
                !paint(" " + s.substr(at), 2, price) || label.lastY >= price.firstY) {
                std::fprintf(stderr, "Caption %zu failed at %d x %d\n", i, width, height);
                return false;
            }
            for (const Ink *part : {&both, &label, &price})
                for (int y = part->top; y < part->top + part->h; ++y)
                    for (int x = part->left; x < part->left + part->w; ++x)
                        if (both.sample(x, y) != label.sample(x, y) + price.sample(x, y)) {
                            std::fprintf(stderr, "Changed ink at %d x %d, caption %zu\n", width, height, i);
                            return false;
                        }
            ++count;
        }
    }
    std::printf("Verified %u signed caption draws, minimum horizontal margin %.3f px\n", count, margin);
    return count == 375;
}
} // namespace page_test
