// The same expanded range list must work when the player changes fonts.
// This runs with our own test atlas. No host code or plugin writes.
namespace room::atlas {
namespace fixture {
static constexpr unsigned extended[] = {32, 0x4ff, 0x500, 0x52f, 0x1c80, 0x1eff,
                                        0x2c60, 0x2dff, 0xa640, 0xab6f, 0};

bool covers(const unsigned *p, unsigned code) {
    for (; *p; p += 2)
        if (p[0] <= code && code <= p[1]) return true;
    return false;
}
}
// Disposable activation process only. Simulate a future owner with
// sufficient ranges and make sure no hook, file mapping or reset is needed.
extern "C" bool room_native_coverage_fixture() {
    if (installed != 4 || pair || original || active.load() || pending.load()) return false;
    auto saved = host;
    volatile char flag = 0;
    host.ranges = fixture::extended;
    host.count = unsigned(std::size(fixture::extended) - 1);
    host.refresh = &flag;
    room_font_language("sr");
    room_refresh_fonts();
    auto &plan = plans[unsigned(Script::Base)];
    bool untouched = installed == 4 && !pair && !original && !flag && !active.load() &&
                     !pending.load() && !plan.glyphs.empty() && plan.missing.empty() && !plan.supplement;
    // A later language can need an extension. Switching back restores
    // native ranges once, even though the callbacks remain installed.
    room_font_language("he");
    room_refresh_fonts();
    bool enabled = installed == 3 && flag == 1 && active.load() && pending.load();
    flag = 0;
    room_font_language("sr");
    room_refresh_fonts();
    bool restored = flag == 1 && !active.load() && !pending.load();
    flag = 0;
    room_refresh_fonts();
    host = saved;
    plan = {};
    plans[unsigned(Script::Hebrew)] = {};
    return untouched && enabled && restored && !flag;
}

extern "C" int room_font_fixture() {
    using namespace fixture;
    static constexpr unsigned primary[] = {32,255,0x400,0x4ff,0xfffd,0xfffd,0};
    static constexpr unsigned icons[] = {0xf000,0xf1ff,0};
    unsigned char sites[5]{};
    volatile char flag = 0;
    Layout layout{nullptr, primary, &flag, 6, {sites, sites+1, sites+2, sites+3}};
    auto plan = prepare(script("sr"), layout);
    auto &list = plan.glyphs;
    auto table = list.data();
    if (!request(&flag) || flag != 1 || !request(&flag) || flag != 1) return __LINE__;
    flag = 2;
    if (request(&flag) || flag != 2) return __LINE__;
    if (select(layout, sites, primary, nullptr, nullptr) != primary ||
        select(layout, sites+4, primary, &plan, nullptr) != primary ||
        select(layout, sites, icons, &plan, nullptr) != icons) return __LINE__;
    for (unsigned i = 0; i < 4; ++i) {
        if (select(layout, sites+i, primary, &plan, nullptr) != table ||
            select(layout, sites+i, primary, &plan, &plan) !=
                (i % 2 ? plan.missing.data() : table)) return __LINE__;
    }
    if (!covers(plan.missing.data(), 0x10c) || covers(plan.missing.data(), 0x410) ||
        covers(plan.missing.data(), 0xfffd)) return __LINE__;
    // A native range can subsume or split our ranges. Leave its exact
    // table in place and still allow an uncovered script to opt in later.
    Layout future{nullptr, extended, &flag, 10, {sites, sites+1}};
    auto native = prepare(script("sr"), future);
    auto korean = prepare(script("ko"), future);
    if (!native.missing.empty() || korean.missing.empty() ||
        select(future, sites, extended, &native, nullptr) != extended ||
        covers(korean.missing.data(), 0x10c) || !covers(korean.missing.data(), L'한')) return __LINE__;
    if (!covers(table, 0xfffd) || !covers(table, 0x52f)) return __LINE__;
    for (auto pair : {std::pair{"el", L'α'}, {"he", L'א'}, {"ar", L'ش'},
                      {"ko", L'한'}, {"zh", L'中'}, {"ja", L'あ'}}) {
        auto extra = prepare(script(pair.first), layout);
        if (!covers(extra.glyphs.data(), pair.second) || covers(table, pair.second)) return __LINE__;
    }
    std::vector<ImWchar> glyphs(list.begin(), list.end());
    ImFontAtlas atlas;
    auto font = atlas.AddFontDefault();
    if (!atlas.Build() || font->FindGlyphNoFallback(0x10c)) return __LINE__;
    atlas.Clear();
    char path[MAX_PATH]{};
    auto length = GetWindowsDirectoryA(path, MAX_PATH);
    if (!length || length >= MAX_PATH || strcat_s(path, "\\Fonts\\segoeui.ttf")) return __LINE__;
    static constexpr ImWchar limited[] = {32,255,0x400,0x4ff,0};
    font = atlas.AddFontFromFileTTF(path, 18, nullptr, limited);
    if (!font || !atlas.Build() || font->FindGlyphNoFallback(0x10c) ||
        !font->FindGlyphNoFallback('A')) return __LINE__;
    auto query = [&](unsigned c) {
        return font->FindGlyphNoFallback(ImWchar(c)) ? fallback::Coverage::Present : fallback::Coverage::Missing;
    };
    // Exercise the foreign ImWchar32 layout and recheck after an atlas change.
    std::vector<unsigned> indices(512, ~0u), records(5120);
    for (unsigned c : {65u, 97u, 67u, 0x10cu}) {
        indices[c] = c;
        records[c * 10] = c << 2;
    }
    fallback::Vector map{512, 512, indices.data()};
    fallback::Face mock{map, 1, 16, map, {512, 512, records.data()}};
    char sample[32] = "{ffffff}Č";
    fallback::apply(sample, &mock);
    if (strcmp(sample, "{ffffff}Č")) return __LINE__;
    indices[0x10c] = ~0u;
    records[650] = 0;
    fallback::apply(sample, &mock);
    if (strcmp(sample, "{ffffff}Č")) return __LINE__;
    records[650] = 65u << 2;
    fallback::apply(sample, &mock);
    if (strcmp(sample, "{ffffff}C")) return __LINE__;
    char reduced[128] = "{ff0000}ČćŠŽ Đđ Ł Æ Привет";
    fallback::adapt(reduced, sizeof reduced, query);
    if (strcmp(reduced, "{ff0000}CcSZ Dd L Æ Привет")) return __LINE__;
    char foreign[128] = "Ελληνικά";
    fallback::adapt(foreign, sizeof foreign, query);
    if (strcmp(foreign, "Ellenika")) return __LINE__;
    char unavailable[8] = "Č";
    fallback::adapt(unavailable, sizeof unavailable, [](unsigned) { return fallback::Coverage::Missing; });
    if (strcmp(unavailable, "Č")) return __LINE__;
    auto advance = font->FindGlyphNoFallback('A')->AdvanceX;
    atlas.Clear();
    font = atlas.AddFontFromFileTTF(path, 18, nullptr, glyphs.data());
    if (!font || !atlas.Build() || atlas.Fonts.Size != 1 || !font->FindGlyphNoFallback('A') ||
        font->FindGlyphNoFallback('A')->AdvanceX != advance) return __LINE__;
    for (auto c : std::wstring(L"ČčĆćĐđŠšŽžЂђЈјЉљЊњЋћЏџ"))
        if (!covers(table, c) || !font->FindGlyphNoFallback(c)) return __LINE__;
    char unchanged[64] = "ČčĆćĐđŠšŽž";
    fallback::adapt(unchanged, sizeof unchanged, query);
    if (strcmp(unchanged, "ČčĆćĐđŠšŽž")) return __LINE__;
    // A failed custom font load must not opt in to default supplementation.
    Blob empty{}, selected{sites, sizeof sites};
    plan.supplement = systemFace(Script::Base);
    native.supplement = plan.supplement;
    if (supplement(&native, 0, &empty) != &empty) return __LINE__;
    auto face = supplement(&plan, 0, &empty);
    if (!face || !face->data || face != plan.supplement ||
        supplement(&plan, 1, &empty) != &empty || supplement(&plan, 1, &selected) != &selected ||
        supplement(&plan, 0, &selected) != &selected || supplement(&plan, 0, nullptr) ||
        supplement(nullptr, 0, &empty) != &empty) return __LINE__;
    atlas.Clear();
    font = atlas.AddFontDefault();
    std::vector<ImWchar> missing(plan.missing.begin(), plan.missing.end());
    ImFontConfig merge;
    merge.MergeMode = true;
    merge.FontDataOwnedByAtlas = false;
    if (!atlas.AddFontFromMemoryTTF(const_cast<void *>(face->data), int(face->size), 18,
                                   &merge, missing.data()) || !atlas.Build()) return __LINE__;
    for (auto c : std::wstring(L"ČčĆćĐđŠšŽž"))
        if (!font->FindGlyphNoFallback(c)) return __LINE__;
    // Switching to a custom face without the glyph removes the supplement.
    atlas.Clear();
    ImFontConfig cfg;
    cfg.GlyphRanges = glyphs.data();
    font = atlas.AddFontDefault(&cfg);
    if (!atlas.Build() || atlas.Fonts.Size != 1 || font->FindGlyphNoFallback(0x10c)) return __LINE__;
    return 0;
}

extern "C" bool room_font_layout(HMODULE module, unsigned *offsets) {
    Layout layout{};
    if (!identify(module, layout)) return false;
    if (!layout.callers[3]) return false; // Regular and outline, default and custom.
    offsets[0] = uintptr_t(layout.getter) - uintptr_t(module);
    offsets[1] = uintptr_t(layout.ranges) - uintptr_t(module);
    offsets[2] = uintptr_t(layout.refresh) - uintptr_t(module);
    offsets[3] = layout.pair ? uintptr_t(layout.pair) - uintptr_t(module) : 0;
    return true;
}
} // namespace room::atlas
